package bridge

import (
	"net/netip"
	"testing"

	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/rules"
	"github.com/metacubex/mihomo/tunnel"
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

func TestLiveGroupsKeepSelectedNodeAndTrackReloads(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	engine := &Engine{}
	t.Cleanup(engine.Stop)
	t.Cleanup(func() { _ = UpdateLocalRules("[]", "rule") })
	engine.SetProtectFunc(func(int) bool { return true })
	const groups = `[{"domains":["api.example.org"],"target":"proxy","exact":true,"enabled":true},{"domains":["example.org"],"target":"reject","enabled":true}]`
	for _, name := range []string{"First", "Second"} {
		profile := `proxies:
  - {name: a, type: http, server: 100.64.0.2, port: 1080}
proxy-groups:
  - {name: ` + name + `, type: select, proxies: [a]}
rules:
  - MATCH,DIRECT
`
		if _, err := engine.ApplySubscription([]byte(profile), engine.SelectedNode()); err != nil {
			t.Fatal(err)
		}
		if name == "First" {
			if err := engine.Select("a"); err != nil {
				t.Fatal(err)
			}
			if err := UpdateLocalRules(groups, "rule"); err != nil {
				t.Fatal(err)
			}
		}
		check := func(n int, adapter string) {
			t.Helper()
			rules := tunnel.Rules()
			if len(rules) != n || rules[0].Adapter() != adapter || engine.SelectedNode() != "a" {
				t.Fatalf("unexpected live table for %s: %v", name, rules)
			}
		}
		check(3, name)
		if err := UpdateLocalRules(groups, "direct"); err != nil {
			t.Fatal(err)
		}
		check(1, "DIRECT")
		if err := UpdateLocalRules(groups, ""); err != nil {
			t.Fatal(err)
		}
		check(1, "DIRECT")
		if err := UpdateLocalRules(groups, "rule"); err != nil {
			t.Fatal(err)
		}
		check(3, name)
	}
	if err := UpdateLocalRules("[]", ""); err != nil {
		t.Fatal(err)
	}
	if rules := tunnel.Rules(); len(rules) != 1 || rules[0].Adapter() != "DIRECT" {
		t.Fatal("subscription did not recover")
	}
}
