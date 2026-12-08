package internal

func (e *Engine) TunSettings() ([]string, []string) {
	e.syncMsgMux.Lock()
	routeManager := e.routeManager
	dnsServer := e.dnsServer
	e.syncMsgMux.Unlock()

	var routes []string
	if routeManager != nil {
		routes = routeManager.CurrentRouteRange()
	}

	var searchDomains []string
	if dnsServer != nil {
		searchDomains = dnsServer.SearchDomains()
	}

	return routes, searchDomains
}

// RoutingDomains is the zones the NetBird resolver answers, including match-only zones.
func (e *Engine) RoutingDomains() []string {
	e.syncMsgMux.Lock()
	dnsServer := e.dnsServer
	e.syncMsgMux.Unlock()
	if dnsServer == nil {
		return nil
	}
	return dnsServer.RoutingDomains()
}
