        case let s where s.hasPrefix("PixiuApply:"):
            guard let client = adapter?.client else {completionHandler(nil);return}
            do {
                let value = try client.pixiuApplyProfile(String(s.dropFirst("PixiuApply:".count)))
                completionHandler(value.data(using:.utf8))
            } catch {completionHandler(nil)}
        case let s where s.hasPrefix("PixiuControl:"):
            let parts = s.dropFirst("PixiuControl:".count).split(separator:":",maxSplits:1,omittingEmptySubsequences:false)
            guard let client = adapter?.client, parts.count == 2 else {completionHandler(nil);return}
            do {
                let value = try client.pixiuNativeControl(String(parts[0]),arg:String(parts[1]))
                completionHandler(value.data(using:.utf8))
            } catch {completionHandler(nil)}
        case let s where s.hasPrefix("PixiuNativeSelect:"):
            guard let client = adapter?.client else {completionHandler(nil);return}
            let name = String(s.dropFirst("PixiuNativeSelect:".count))
            DispatchQueue.global(qos:.userInitiated).async {
                do {
                    client.pixiuSetRoutes(self.tunnelManager.pixiuStayRoutes())
                    try client.pixiuSetOverlayDNS(self.tunnelManager.pixiuOverlayResolver(), suffixes:self.tunnelManager.pixiuOverlaySuffixes())
                    self.tunnelManager.setPixiuDefaultRoute(true)
                    try client.pixiuSelectNode(name,iface:self.pixiuPhysicalInterface())
                    completionHandler(Data("ok".utf8))
                } catch {
                    self.pixiuClear()
                    completionHandler(nil)
                }
            }
