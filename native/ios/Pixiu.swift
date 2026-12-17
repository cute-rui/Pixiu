
#if os(iOS)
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
    let model: ViewModel
    let advanced: () -> Void

    @MainActor final class Session {
        let id = UInt64.random(in: 1...UInt64.max)
        var app: UnsafeMutableRawPointer?
        let vm: ViewModel
        let advanced: () -> Void
        private var selected = ""
        private let file = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("pixiu-native.yaml")
        private var yaml: String { (try? String(contentsOf: file,encoding: .utf8)) ?? "" }

        init(_ model: ViewModel,_ advanced: @escaping () -> Void) {
            self.vm = model
            self.advanced = advanced
        }

        func request(_ op: String, _ arg: String, reply: @escaping (Any?) -> Void) {
            let vpn = vm.networkExtensionAdapter
            if vm.mdmRestrictions.features.disableNetworks &&
                ["apply","select","settings","routes","select-route","deselect-route"].contains(op) { reply(nil); return }
            switch op {
            case "native": reply([String:String]()); advanced()
            case "up": vm.connect(); reply(["message":"已请求连接"])
            case "down": vm.close(); reply(["message":"已请求断开"])
            case "wifi":
                UserDefaults(suiteName: GlobalConstants.userPreferencesSuiteName)?.set(arg,forKey:GlobalConstants.keyWifiBlacklist)
                reply(["message":"黑名单已保存"])
            case "load","status":
                let peers = vm.peerViewModel.peerInfo.map { p in
                    ["fqdn":p.fqdn,"netbirdIp":p.ip,"status":p.connStatus,
                     "connectionType":p.relayed ? "Relay" : "P2P","latency":p.latency,
                     "transferReceived":String(p.bytesRx),"transferSent":String(p.bytesTx)]
                }
                let status: [String:Any] = ["netbirdIp":vm.ip,"fqdn":vm.fqdn,"daemonStatus":vm.extensionStateText,
                    "engine":selected.isEmpty ? "未指定" : selected,"peers":["details":peers]]
                var result: [String:Any] = ["status":status,"selected":selected]
                if op == "load" {
                    #if targetEnvironment(simulator)
                    NSLog("Pixiu: Rust dashboard requested host state")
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
                    reply(["output":routes.routeSelectionInfo.map { ($0.selected ? "✓ " : "· ") + $0.name + "    " + ($0.network ?? "") }.joined(separator:"\n")])
                }
            case "select-route","deselect-route":
                guard !arg.isEmpty else {reply(nil);return}
                let done: (Result<RoutesSelectionDetails,NetworkExtensionAdapter.RouteRequestError>) -> Void = { result in
                    guard case .success = result else {reply(nil);return}
                    DispatchQueue.main.async { self.request("routes","",reply:reply) }
                }
                if op == "select-route" {vpn.selectRoutes(id:arg,completion:done)} else {vpn.deselectRoutes(id:arg,completion:done)}
            case "details","logs":
                vpn.sendPixiu("PixiuLogs") { answer in reply(answer.map { ["output":$0] }) }
            case "connections","settings","close":
                vpn.sendPixiu("PixiuControl:" + op + ":" + arg) {reply($0)}
            case "apply":
                vpn.sendPixiu("PixiuApply:" + arg) { answer in
                    guard answer != nil else {reply(nil);return}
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
                vpn.sendPixiu("PixiuApply:" + profile) { answer in
                    guard answer != nil else {reply(nil);return}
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
    func makeCoordinator() -> Session { Session(model,advanced) }
    func makeUIView(context: Context) -> UIView {
        let session = context.coordinator
        Self.hosts[session.id]=session
        let app=pixiuNew(session.id,pixiuHandle)
        session.app=app
        return Unmanaged<UIView>.fromOpaque(pixiuView(app)).takeUnretainedValue()
    }
    func updateUIView(_ view: UIView, context: Context) {}
    static func dismantleUIView(_ view: UIView, coordinator: Session) {
        hosts.removeValue(forKey:coordinator.id)
        if let app=coordinator.app {pixiuDrop(app);coordinator.app=nil}
    }
}

private struct PixiuOverlay: View {
    @EnvironmentObject var model: ViewModel
    @State private var advanced = false
    var body: some View {
        ZStack(alignment: .topTrailing) {
            PixiuSurface(model:model,advanced:{advanced=true})
                .opacity(advanced ? 0 : 1).allowsHitTesting(!advanced).accessibilityHidden(advanced)
            if advanced {
                Button("返回 Pixiu") { advanced=false }
                    .padding(10).background(Color(.systemBackground)).cornerRadius(8)
                    .frame(maxWidth:.infinity,maxHeight:.infinity,alignment:.topTrailing)
            }
        }
    }
}
#endif
