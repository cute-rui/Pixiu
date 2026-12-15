package bridge

import (
	"strings"
	"testing"

	"github.com/metacubex/mihomo/config"
	"gopkg.in/yaml.v3"
)

func TestRuleProfileIsAcceptedByMihomo(t *testing.T) {
	const (
		server   = "100.64.8.8"
		port     = 8388
		cipher   = "rc4-md5"
		password = "unit-secret"
	)
	raw, err := RuleProfile(server, port, cipher, password)
	if err != nil {
		t.Fatal(err)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(raw, &doc); err != nil {
		t.Fatal(err)
	}
	if doc["mode"] != "rule" {
		t.Fatalf("mode = %#v", doc["mode"])
	}
	proxies, _ := doc["proxies"].([]any)
	if len(proxies) != 1 {
		t.Fatalf("proxies = %#v", doc["proxies"])
	}
	proxy, _ := proxies[0].(map[string]any)
	if proxy["name"] != "sjc" || proxy["type"] != "ss" || proxy["server"] != server || proxy["cipher"] != cipher || proxy["password"] != password {
		t.Fatalf("proxy = %#v", proxy)
	}
	switch got := proxy["port"].(type) {
	case int:
		if got != port {
			t.Fatalf("port = %d", got)
		}
	case uint64:
		if got != port {
			t.Fatalf("port = %d", got)
		}
	default:
		t.Fatalf("port = %#v", proxy["port"])
	}
	rules, _ := doc["rules"].([]any)
	if len(rules) != 1 || rules[0] != "MATCH,Proxy" {
		t.Fatalf("rules = %#v", rules)
	}
	if _, err := config.Parse(raw); err != nil {
		t.Fatal(err)
	}
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := config.Parse(rt.YAML); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(rt.YAML), "rc4-md5") || !strings.Contains(string(rt.YAML), server) {
		t.Fatalf("runtime dropped the exit:\n%s", rt.YAML)
	}
}
