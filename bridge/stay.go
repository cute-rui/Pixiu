package bridge

import (
	"net/netip"
	"strings"
)

// StayPrefixes parses a TUN route list and drops default routes.
// A default route in the divert keep-list would pin every packet to WireGuard.
func StayPrefixes(text string) []netip.Prefix {
	if strings.TrimSpace(text) == "" {
		return nil
	}
	var out []netip.Prefix
	for _, field := range strings.FieldsFunc(text, func(r rune) bool {
		return r == ';' || r == ',' || r == '\n' || r == ' ' || r == '\t'
	}) {
		p, err := netip.ParsePrefix(field)
		if err != nil {
			continue
		}
		p = p.Masked()
		if !p.IsValid() || DefaultRoute(p) {
			continue
		}
		out = append(out, p)
	}
	return out
}
