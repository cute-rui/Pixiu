package bridge

import (
	"net/netip"
	"testing"
)

func TestStayPrefixesDropsDefaultRoutes(t *testing.T) {
	got := StayPrefixes("100.64.0.0/16;8.0.0.0/9;0.0.0.0/0;::/0, example.com")
	want := []netip.Prefix{
		netip.MustParsePrefix("100.64.0.0/16"),
		netip.MustParsePrefix("8.0.0.0/9"),
	}
	if len(got) != len(want) {
		t.Fatalf("prefixes = %v", got)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("prefixes = %v", got)
		}
	}
	if StayPrefixes("") != nil {
		t.Fatal("empty route list was not empty")
	}
}
