package bridge

import "net/netip"

// Stay reports destinations that remain on the NetBird tunnel.
//
// The overlay stays. A selected NetBird network stays when it is not a default
// route. Mihomo decides every other destination, using the subscription rules
// as written. Those rules keep RULE-SET, GEOIP, GEOSITE, and their providers.
//
// A dial to a Stay address is not protected, so it enters NetBird. Every other
// Mihomo socket is protected, or bound to the physical interface where the
// platform has no protect hook.
func Stay(addr netip.Addr, extra []netip.Prefix) bool {
	return Overlay(addr, withoutDefault(extra))
}

// DefaultRoute reports 0.0.0.0/0 and ::/0. Mihomo is that exit. A selected
// NetBird default route is not a second one.
func DefaultRoute(p netip.Prefix) bool {
	return p.IsValid() && p.Bits() == 0 && p.Addr().IsUnspecified()
}

func withoutDefault(prefixes []netip.Prefix) []netip.Prefix {
	if len(prefixes) == 0 {
		return nil
	}
	out := make([]netip.Prefix, 0, len(prefixes))
	for _, p := range prefixes {
		if DefaultRoute(p) {
			continue
		}
		out = append(out, p)
	}
	return out
}
