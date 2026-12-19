package bridge

import (
	"net/netip"
	"testing"

	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/rules"
)

func TestLocalRulesInOrder(t *testing.T) {
	guard, err := rules.ParseRule("IP-CIDR6", "::/0", "REJECT", []string{"no-resolve"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	fallback, err := rules.ParseRule("MATCH", "", "DIRECT", nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	base := []C.Rule{guard, fallback}
	groups := []domainGroup{
		{[]string{"api.example.org"}, "proxy", true, true},
		{[]string{"example.org", "other.example"}, "reject", false, true},
		{[]string{"disabled.example"}, "reject", false, false},
	}
	for _, selector := range []string{"West", "East"} {
		effective, err := withGroups(base, selector, groups, false)
		if err != nil {
			t.Fatal(err)
		}
		for _, tc := range []struct{ host, ip, want string }{
			{"api.example.org", "192.0.2.1", selector},
			{"api.example.org", "2001:db8::1", "REJECT"},
			{"sub.api.example.org", "192.0.2.1", "REJECT"},
			{"example.org", "192.0.2.1", "REJECT"},
			{"sub.other.example", "192.0.2.1", "REJECT"},
			{"disabled.example", "192.0.2.1", "DIRECT"},
			{"notexample.org", "192.0.2.1", "DIRECT"},
		} {
			m := &C.Metadata{Host: tc.host, DstIP: netip.MustParseAddr(tc.ip)}
			target := ""
			for _, rule := range effective {
				if ok, adapter := rule.Match(m, C.RuleMatchHelper{}); ok {
					target = adapter
					break
				}
			}
			if target != tc.want {
				t.Fatalf("%v: got %q", tc, target)
			}
		}
	}
	for _, bypass := range []bool{true, false} {
		if !bypass {
			groups = nil
		}
		restored, err := withGroups(base, "Exit", groups, bypass)
		if err != nil || len(restored) != 2 || restored[0] != guard || restored[1] != fallback {
			t.Fatal("subscription rules not restored")
		}
	}
}
