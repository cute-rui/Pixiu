package bridge

import (
	"net/netip"
	"testing"
)

func TestStayKeepsOverlayAndNonDefaultNetworks(t *testing.T) {
	extra := []netip.Prefix{
		netip.MustParsePrefix("8.0.0.0/9"),
		netip.MustParsePrefix("0.0.0.0/0"),
		netip.MustParsePrefix("::/0"),
	}
	if !Stay(netip.MustParseAddr("100.64.1.88"), extra) {
		t.Fatal("overlay address left NetBird")
	}
	if !Stay(netip.MustParseAddr("8.8.8.8"), extra) {
		t.Fatal("selected non-default network left NetBird")
	}
	if Stay(netip.MustParseAddr("1.1.1.1"), extra) {
		t.Fatal("public address stayed because a default route was selected")
	}
}

func TestDefaultRoute(t *testing.T) {
	if !DefaultRoute(netip.MustParsePrefix("0.0.0.0/0")) || !DefaultRoute(netip.MustParsePrefix("::/0")) {
		t.Fatal("default routes were not recognized")
	}
	if DefaultRoute(netip.MustParsePrefix("8.0.0.0/9")) || DefaultRoute(netip.MustParsePrefix("100.64.0.0/10")) {
		t.Fatal("a narrower network was treated as the default exit")
	}
}
