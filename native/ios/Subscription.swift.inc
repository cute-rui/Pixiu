
// gomobile returns a nonnull string and an NSError out-parameter. Supply
// the throwing overload the existing packet provider calls.
#if os(iOS)
private extension NetBirdSDKClient {
    func pixiuUpdateSubscription(_ url: String) throws -> String {
        var error: NSError?
        let nodes = pixiuUpdateSubscription(url, error: &error)
        if let error = error { throw error }
        return nodes
    }
}
#endif
