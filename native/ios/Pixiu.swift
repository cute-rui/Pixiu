
import SwiftUI
import NetworkExtension
import SafariServices
import CoreLocation
import Darwin

// Mach counts integer_t words, including the padding in the supplied structure.
private func readStats<T>(_ sample: inout T,
                          _ read: (UnsafeMutablePointer<integer_t>, inout mach_msg_type_number_t) -> kern_return_t) -> Bool {
    let words = MemoryLayout<T>.stride / MemoryLayout<integer_t>.stride
    var count = mach_msg_type_number_t(words)
    return withUnsafeMutablePointer(to: &sample) { ptr in
        ptr.withMemoryRebound(to: integer_t.self, capacity: words) { read($0, &count) == KERN_SUCCESS }
    }
}

private func resourceSample() -> [String: Any] {
    let process = ProcessInfo.processInfo
    var result: [String: Any] = [
        "cores": process.activeProcessorCount, "total": process.physicalMemory,
        "uptimeMs": UInt64(process.systemUptime * 1000),
        "processMs": clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) / 1_000_000
    ]
    let host = mach_host_self()
    defer { mach_port_deallocate(mach_task_self_, host) }
    var vm = vm_statistics64_data_t()
    if readStats(&vm, { host_statistics64(host, HOST_VM_INFO64, $0, &$1) }) {
        let pages = UInt64(vm.active_count) + UInt64(vm.wire_count) + UInt64(vm.compressor_page_count)
        result["used"] = pages * UInt64(getpagesize())
    }
    var cpu = host_cpu_load_info_data_t()
    if readStats(&cpu, { host_statistics(host, HOST_CPU_LOAD_INFO, $0, &$1) }) {
        let (user, system, idle, nice) = cpu.cpu_ticks
        let busy = UInt64(user) + UInt64(system) + UInt64(nice)
        result["busyTicks"] = busy
        result["totalTicks"] = busy + UInt64(idle)
    }
    var task = task_vm_info_data_t()
    if readStats(&task, { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &$1) }) {
        result["processBytes"] = task.phys_footprint
    }
    return result
}

// NSH invokes the callback on its engine thread. Copy the JSON before returning.
private func pixiuHandle(_ id: UInt64, _ json: UnsafePointer<CChar>, _ call: UnsafeMutableRawPointer) {
    let request = String(cString: json)
    DispatchQueue.main.async {
        guard let host = PixiuSurface.hosts[id],
              let m = try? JSONSerialization.jsonObject(with: Data(request.utf8)) as? [String: String],
              let op = m["op"], let arg = m["arg"] else { pixiuAnswer(call,nil); return }
        host.request(op,arg) { value in
            guard let value = value,
                  let data = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed]) else {
                pixiuAnswer(call,nil); return
            }
            String(decoding: data, as: UTF8.self).withCString { pixiuAnswer(call,$0) }
        }
    }
}

@MainActor private struct PixiuSurface: UIViewRepresentable {
    static var hosts = [UInt64: Session]()
    @ObservedObject var model: ViewModel
    @ObservedObject var vpn: NetworkExtensionAdapter

    @MainActor final class Session {
        let id = UInt64.random(in: 1...UInt64.max)
        var app: UnsafeMutableRawPointer?
        let vm: ViewModel
        private var selected = ""
        private var browserOpened = false
        private var lastConnection: [String:String]?
        private var phase: String {
            vm.networkExtensionAdapter.showBrowser ? "等待登录" : vm.extensionStateText
        }

        // The model observes NEVPNStatusDidChange. Push only changed fields,
        // independently of the provider's much slower peer and traffic replies.
        func connectionChanged() {
            guard let app else { return }
            let vpn = vm.networkExtensionAdapter
            if vpn.showBrowser { browserOpened = true }
            let success = browserOpened && vpn.loginSucceeded && !vpn.showBrowser
            if success || vpn.loginErrorMessage != nil { browserOpened = false }
            let connected = phase == "Connected"
            let status = ["daemonStatus":phase, "netbirdIp":connected ? vm.ip : "",
                          "fqdn":connected ? vm.fqdn : "", "engine":connected && !selected.isEmpty ? selected : "未指定"]
            guard status != lastConnection || success else { return }
            lastConnection = status
            let event: [String:Any] = ["status":status,"selected":connected ? selected : "","loginSucceeded":success]
            guard let data = try? JSONSerialization.data(withJSONObject:event) else { return }
            String(decoding:data,as:UTF8.self).withCString { pixiuConnection(app,$0) }
        }
        private let location=CLLocationManager()
        private let file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("pixiu-native.yaml")
        private var rulesFile: URL { file.deletingLastPathComponent().appendingPathComponent("local-rules.json") }
        private func localRules() throws -> String {
            if !FileManager.default.fileExists(atPath:rulesFile.path) { return "[]" }
            return try String(contentsOf:rulesFile,encoding:.utf8)
        }
        private var yaml: String { (try? String(contentsOf: file,encoding: .utf8)) ?? "" }

        init(_ model: ViewModel) {
            self.vm = model
        }

        private func managementAddress(_ id: String) -> String? {
            let policy = vm.mdmRestrictions.mdm
            if policy.managesManagementURL { return policy.managementURL }
            let manager = ProfileManager.shared
            if let url = manager.managementURL(forID: id), !url.isEmpty { return url }
            // Never substitute a different account's server or mask a broken config.
            guard let path = manager.configPath(forID: id),
                  !FileManager.default.fileExists(atPath: path) else { return nil }
            if id == ProfileManager.defaultProfileID, manager.listProfiles().count == 1,
               let legacy = Preferences.loadManagementURL(), !legacy.isEmpty { return legacy }
            return "https://api.netbird.io"
        }

        func request(_ op: String, _ arg: String, reply: @escaping (Any?) -> Void) {
            let vpn = vm.networkExtensionAdapter
            if vm.mdmRestrictions.features.disableNetworks &&
                ["save-local-rules","discover","store","apply","select","test-node","routes","select-route","deselect-route"].contains(op) { reply(nil); return }
            switch op {
            case "resources":
                reply(resourceSample())
            case "profiles","switch-profile","add-profile","remove-profile","logout-profile","rename-profile":
                guard !vm.mdmRestrictions.features.disableProfiles else {reply(nil);return}
                let manager = ProfileManager.shared
                do {
                    switch op {
                    case "add-profile": _ = try manager.addProfile(arg)
                    case "remove-profile": try manager.removeProfile(id:arg)
                    case "logout-profile": try manager.logoutProfile(id:arg)
                    case "rename-profile":
                        let pair = try JSONDecoder().decode([String].self, from: Data(arg.utf8))
                        guard pair.count == 2 else {reply(nil);return}
                        try manager.renameProfile(id:pair[0],to:pair[1])
                    case "switch-profile":
                        guard vm.extensionState == .disconnected || vm.extensionState == .invalid else {reply(nil);return}
                        try manager.switchProfile(id:arg)
                        vm.switchConnectionInfo(toID:arg)
                        vm.reloadConfiguration()
                    default: break
                    }
                    let rows: [[String:Any]] = manager.listProfiles().map {
                        ["name":$0.name, "id":$0.id, "active":$0.isActive,
                         "address":managementAddress($0.id) ?? ""]
                    }
                    reply(["profiles":rows])
                } catch {reply(nil)}
            case "discover":
                guard let profile = ProfileManager.shared.activeProfile(),
                      let address = managementAddress(profile.id) else {reply(nil);return}
                DispatchQueue.global(qos: .userInitiated).async {
                    let raw = NetBirdSDKPixiuDiscover(address, pixiuResolvers(), nil)
                    let result = try? JSONSerialization.jsonObject(with: Data(raw.utf8))
                    DispatchQueue.main.async { reply(result) }
                }
            case "server-info":
                guard let profile = ProfileManager.shared.activeProfile(),
                      let address = managementAddress(profile.id) else {reply(nil);return}
                let managed = vm.mdmRestrictions.features.disableUpdateSettings ||
                    vm.mdmRestrictions.mdm.managesManagementURL
                reply(["management":["address":address,"account":profile.name,"managed":managed] as [String:Any]])
            case "server":
                guard !vm.mdmRestrictions.features.disableUpdateSettings,
                      !vm.mdmRestrictions.mdm.managesManagementURL,
                      vm.extensionState == .disconnected || vm.extensionState == .invalid,
                      let path=ProfileManager.shared.activeConfigPath(),
                      let pair=try? JSONDecoder().decode([String].self,from:Data(arg.utf8)), pair.count==2
                else {reply(nil);return}
                Task { @MainActor in
                    let server=ServerViewModel(configurationFilePath:path,deviceName:UIDevice.current.name)
                    if pair[1].isEmpty {await server.changeManagementServerAddress(managementServerUrl:pair[0])}
                    else {await server.loginWithSetupKey(managementServerUrl:pair[0],setupKey:pair[1])}
                    guard server.isOperationSuccessful else {reply(nil);return}
                    self.vm.reloadConfiguration()
                    reply(["message":"管理服务器已保存"])
                }
            case "toggle","preferences","psk","demand-wifi","demand-cell","demand-add","demand-drop":
                guard !vm.mdmRestrictions.mdm.hidesAdvancedView,
                      op == "preferences" || !vm.mdmRestrictions.features.disableUpdateSettings else {reply(nil);return}
                let mdm = vm.mdmRestrictions.mdm
                let locked = ["psk":mdm.preSharedKey, "rosen":mdm.rosenpassEnabled,
                              "permissive":mdm.rosenpassPermissive, "jobs":mdm.remoteJobsAllowed,
                              "onDemand":mdm.disableAutoConnect]
                if op == "preferences" { vm.loadPreSharedKey() }
                if op.hasPrefix("demand-") {
                    guard !vm.mdmRestrictions.mdm.disableAutoConnect else {reply(nil);return}
                    switch op {
                    case "demand-wifi":
                        guard let value=WiFiOnDemandPolicy(rawValue:arg) else {reply(nil);return}
                        vm.onDemandWiFiPolicy=value
                    case "demand-cell":
                        guard let value=CellularOnDemandPolicy(rawValue:arg) else {reply(nil);return}
                        vm.onDemandCellularPolicy=value
                    case "demand-add":
                        if location.authorizationStatus == .notDetermined {location.requestWhenInUseAuthorization()}
                        vm.addOnDemandWiFiNetwork(arg)
                    default: vm.onDemandWiFiNetworks.removeAll {$0==arg}
                    }
                    vm.saveOnDemandSettings()
                }
                if op=="psk" {
                    guard !vm.mdmRestrictions.mdm.preSharedKey else {reply(nil);return}
                    vm.presharedKey=arg
                    if arg.isEmpty {vm.removePreSharedKey()} else {vm.updatePreSharedKey()}
                }
                if op=="toggle" {
                    guard locked[arg] != true else {reply(nil);return}
                    switch arg {
                    case "relay": vm.setForcedRelayConnection(isEnabled:!vm.getForcedRelayConnectionEnabled())
                    case "trace": vm.traceLogsEnabled.toggle()
                    case "rosen": vm.setRosenpassEnabled(enabled:!vm.getRosenpassEnabled())
                    case "permissive": vm.setRosenpassPermissive(permissive:!vm.getRosenpassPermissive())
                    case "jobs": vm.setRemoteJobsAllowed(allowed:!vm.remoteJobsAllowed)
                    case "ipv6": vm.setDisableIPv6(disabled:!vm.disableIPv6)
                    case "onDemand":
                        vm.setConnectOnDemand(isEnabled:!vm.getConnectOnDemandEnabled()) { ok in
                            DispatchQueue.main.async {
                                if ok {self.request("preferences","",reply:reply)} else {reply(nil)}
                            }
                        }
                        return
                    default: reply(nil);return
                    }
                }
                reply(["readOnly":vm.mdmRestrictions.features.disableUpdateSettings,
                    "locked":locked,
                    "preferences":["hasPsk":vm.presharedKeySecure,"relay":vm.getForcedRelayConnectionEnabled(), "trace":vm.traceLogsEnabled,
                    "rosen":vm.getRosenpassEnabled(), "permissive":vm.getRosenpassPermissive(), "ipv6":vm.disableIPv6,
                    "jobs":vm.remoteJobsAllowed, "onDemand":vm.getConnectOnDemandEnabled()],
                       "cellularPolicy":vm.onDemandCellularPolicy.rawValue,"wifiPolicy":vm.onDemandWiFiPolicy.rawValue,
                       "ssids":vm.onDemandWiFiNetworks])
            case "up":
                vm.connect()
                connectionChanged()
                reply([String:String]())
            case "down":
                if browserOpened && !vpn.loginSucceeded {
                    browserOpened = false
                    vm.cancelPendingLogin()
                } else {
                    vm.close()
                }
                // performClose publishes the pending state on the next main turn.
                DispatchQueue.main.async {
                    self.connectionChanged()
                    reply([String:String]())
                }
            case "wifi":
                if !arg.isEmpty && location.authorizationStatus == .notDetermined {location.requestWhenInUseAuthorization()}
                UserDefaults(suiteName: GlobalConstants.userPreferencesSuiteName)?.set(arg,forKey:GlobalConstants.keyWifiBlacklist)
                reply(["wifi":arg,"message":"已保存"])
            case "load","status":
                let devices = vm.peerViewModel.peerInfo
                var peers: [String:Any] = [:]
                if arg == "devices" {
                    peers["details"] = devices.map { p in
                        ["fqdn":p.fqdn,"netbirdIp":p.ip,"status":p.connStatus,
                         "connectionType":p.relayed ? "Relay" : "P2P","latency":p.latency,
                         "transferReceived":String(p.bytesRx),"transferSent":String(p.bytesTx)]
                    }
                } else if arg != "nodes" {
                    peers["count"] = devices.count
                    peers["online"] = devices.lazy.filter { $0.connStatus.lowercased() == "connected" || $0.connStatus == "已连接" }.count
                }
                let live = phase == "Connected"
                let status: [String:Any] = ["netbirdIp":live ? vm.ip : "","fqdn":live ? vm.fqdn : "","daemonStatus":phase,
                    "engine":live && !selected.isEmpty ? selected : "未指定","peers":live ? peers : [:]]
                var result: [String:Any] = ["status":status,"selected":live ? selected : ""]
                if op == "load" {
                    #if targetEnvironment(simulator)
                    // A simulator-only readiness marker. simctl console attachment can
                    // stall independently of a running app on a cold CI simulator.
                    let marker=URL(fileURLWithPath:NSHomeDirectory()).appendingPathComponent("tmp/pixiu-dashboard")
                    try? Data(String(ProcessInfo.processInfo.processIdentifier).utf8).write(to:marker,options:.atomic)
                    #endif
                    let prefs=UserDefaults(suiteName: GlobalConstants.userPreferencesSuiteName)
                    result["profile"] = yaml
                    result["wifi"] = prefs?.string(forKey:GlobalConstants.keyWifiBlacklist) ?? ""
                    result["url"] = prefs?.string(forKey:GlobalConstants.keyPixiuSubscription) ?? ""
                }
                reply(result)
            case "fetch":
                guard let url = URL(string: arg), ["http","https"].contains(url.scheme ?? "") else { reply(nil); return }
                URLSession.shared.dataTask(with: url) { data,response,_ in
                    guard let data = data, data.count <= 8*1024*1024,
                          let http = response as? HTTPURLResponse,(200...299).contains(http.statusCode) else {reply(nil);return}
                    reply(String(data:data,encoding:.utf8))
                }.resume()
            case "routes":
                vpn.getRoutes { result in
                    guard let routes=try? result.get() else {reply(nil);return}
                    let rows: [[String:Any]] = routes.routeSelectionInfo.map {
                        ["name": $0.name, "network":$0.network ?? "", "selected":$0.selected, "status":$0.status ?? ""]
                    }
                    reply(["routes":rows])
                }
            case "select-route","deselect-route":
                guard !arg.isEmpty else {reply(nil);return}
                let done: (Result<RoutesSelectionDetails,NetworkExtensionAdapter.RouteRequestError>) -> Void = { result in
                    guard case .success = result else {reply(nil);return}
                    DispatchQueue.main.async { self.request("routes","",reply:reply) }
                }
                if op == "select-route" {vpn.selectRoutes(id:arg,completion:done)} else {vpn.deselectRoutes(id:arg,completion:done)}
            case "debug","logs":
                let action = op == "logs" ? "read" : arg
                vpn.sendPixiu("PixiuControl:debug:" + action) { value in
                    guard let value, let report = try? JSONDecoder().decode([String:String].self, from:Data(value.utf8)) else {reply(nil);return}
                    if report["debug"] == "off" {
                        vpn.sendPixiu("PixiuLogs") { raw in reply(["debug":"off","output":raw ?? ""]) }
                    } else { reply(report) }
                }
            case "details":
                vpn.sendPixiu("PixiuLogs") { answer in reply(answer.map { ["output":$0] }) }
            case "test-node","traffic","connections","close":
                vpn.sendPixiu("PixiuControl:" + op + ":" + arg) {reply($0)}
            case "local-rules":
                guard let raw = try? localRules() else {reply(nil);return}
                reply(["localRules":raw])
            case "save-local-rules":
                guard let previous = try? localRules() else {reply(nil);return}
                let live = vm.extensionState == .connected
                let persist = {
                    do {
                        try FileManager.default.createDirectory(at:self.rulesFile.deletingLastPathComponent(),withIntermediateDirectories:true)
                        try Data(arg.utf8).write(to:self.rulesFile,options:[.atomic,.completeFileProtection])
                        reply(["localRules":arg])
                    } catch {
                        if live { vpn.sendPixiu("PixiuControl:local-rules:" + previous) { _ in reply(nil) } }
                        else { reply(nil) }
                    }
                }
                guard live else {persist();return}
                vpn.sendPixiu("PixiuControl:local-rules:" + arg) { response in
                    guard response == "ok" else { reply(nil);return }
                    DispatchQueue.main.async { persist() }
                }
            case "store":
                do {
                    try FileManager.default.createDirectory(at:file.deletingLastPathComponent(),withIntermediateDirectories:true)
                    try Data(arg.utf8).write(to:file,options:[.atomic,.completeFileProtection])
                    selected=""
                    reply(["message":"已保存，请点选出口","selected":""])
                } catch {reply(nil)}
            case "apply":
                guard let data = try? JSONEncoder().encode(["Profile":arg, "Node":selected, "LocalRules":try localRules()]) else {reply(nil);return}
                vpn.sendPixiu("PixiuApply:" + String(decoding:data,as:UTF8.self)) { result in
                    guard result == "ok" else {reply(nil);return}
                    DispatchQueue.main.async {
                        do {
                            try FileManager.default.createDirectory(at:self.file.deletingLastPathComponent(),withIntermediateDirectories:true)
                            try Data(arg.utf8).write(to:self.file,options:[.atomic,.completeFileProtection])
                            reply(["message":"配置已应用","selected":self.selected])
                        } catch {reply(nil)}
                    }
                }
            case "select":
                let profile = yaml
                guard let data = try? JSONEncoder().encode(["Profile":profile, "Node":arg, "LocalRules":try localRules()]) else {reply(nil);return}
                vpn.sendPixiu("PixiuApply:" + String(decoding:data,as:UTF8.self)) { result in
                    guard result == "ok" else {reply(nil);return}
                    DispatchQueue.main.async {
                        vpn.sendPixiu("PixiuNativeSelect:" + arg){ answer in
                            guard answer == "ok" else {reply(nil);return}
                            DispatchQueue.main.async {
                                self.selected=arg
                                reply(["selected":arg,"profile":profile,"message":"已选用出口"])
                            }
                        }
                    }
                }
            case "clear":
                vpn.sendPixiu("PixiuClear"){ answer in
                    guard answer != nil else {reply(nil);return}
                    DispatchQueue.main.async { self.selected="";reply(["selected":""]) }
                }
            default: reply(nil)
            }
        }
    }
    func makeCoordinator() -> Session { Session(model) }
    func makeUIView(context: Context) -> UIView {
        let session = context.coordinator
        Self.hosts[session.id]=session
        let app=pixiuNew(session.id,pixiuHandle)
        session.app=app
        return Unmanaged<UIView>.fromOpaque(pixiuView(app)).takeUnretainedValue()
    }
    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.connectionChanged()
    }
    static func dismantleUIView(_ view: UIView, coordinator: Session) {
        hosts.removeValue(forKey:coordinator.id)
        if let app=coordinator.app {pixiuDrop(app);coordinator.app=nil}
    }
}

private struct Browser: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> SFSafariViewController {
        SFSafariViewController(url:url)
    }
    func updateUIViewController(_ view: SFSafariViewController, context: Context) {}
}

private struct SessionView: View {
    @ObservedObject var model: ViewModel
    @ObservedObject var vpn: NetworkExtensionAdapter
    @Environment(\.scenePhase) private var phase

    var body: some View {
        PixiuSurface(model:model,vpn:vpn)
            .task(id:phase) {
                guard phase == .active else {model.stopPollingDetails();return}
                if let status=await vpn.loadCurrentConnectionState(), !Task.isCancelled {
                    model.extensionState=status
                    model.updateVPNDisplayState()
                    model.applyStatusSideEffects(for:status)
                }
                guard !Task.isCancelled else {return}
                model.checkExtensionState()
                model.checkLoginRequiredFlag()
                model.refreshMDMRestrictions()
                model.startPollingDetails()
            }
            .sheet(isPresented:$vpn.showBrowser, onDismiss:{
                if vpn.loginSucceeded || vpn.loginErrorMessage != nil { return }
                vpn.resolveLoginAfterBrowserClose { model.cancelPendingLogin() }
            }) {
                if let raw=vpn.loginURL,let url=URL(string:raw),["http","https"].contains(url.scheme ?? "") {
                    Browser(url:url).id(url).ignoresSafeArea()
                } else {Text("无法打开登录地址").onAppear { model.cancelPendingLogin() }}
            }
            .alert("当前 Wi-Fi 已被限制",isPresented:$model.showPixiuWifiAlert) {
                Button("取消",role:.cancel) {}
                Button("仍然连接") {model.performConnect(pixiuExplicit:true)}
            }
            .alert("当前网络不符合按需连接规则",isPresented:$model.showOnDemandConflictAlert) {
                Button("取消",role:.cancel) {}
                Button("关闭按需连接并继续") {model.connectWithOnDemandDisabled()}
            }
            .alert("按需连接将自动重连",isPresented:$model.showOnDemandDisconnectAlert) {
                Button("取消",role:.cancel) {}
                Button("关闭按需连接并断开") {model.closeWithOnDemandDisabled()}
            }
            .alert("需要重新登录",isPresented:$model.showAuthenticationRequired) {
                Button("取消",role:.cancel) {}
                Button("登录") {model.connect()}
            }
            .alert("设置受策略限制",isPresented:$model.showSettingsRejectedAlert) {Button("知道了") {}}
            .alert("登录失败",isPresented:Binding(get:{vpn.loginErrorMessage != nil},
                                                  set:{if !$0 {vpn.loginErrorMessage=nil}})) {
                Button("关闭") {vpn.loginErrorMessage=nil}
            }
    }
}

@main
struct PixiuApp: App {
    @StateObject private var model=ViewModel()
    var body: some Scene {
        WindowGroup {
            SessionView(model:model,vpn:model.networkExtensionAdapter)
        }
    }
}
