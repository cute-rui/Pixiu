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

func TestProbeHostSurvivesRuntimeMerge(t *testing.T) {
	raw, err := RuleProfile("100.64.8.8", 8388, "rc4-md5", "unit-secret")
	if err != nil {
		t.Fatal(err)
	}
	raw = append(raw, []byte("hosts:\n  probe.pixiu.test: 203.0.113.10\ndns:\n  enable: true\n  enhanced-mode: redir-host\n  nameserver:\n    - 1.1.1.1\n")...)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	merged, err := MergeRuntime(rt.YAML, "", nil, OverlayDNS{})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(merged), "probe.pixiu.test") || !strings.Contains(string(merged), "203.0.113.10") {
		t.Fatalf("runtime dropped the probe host:\n%s", merged)
	}
	cfg, err := config.Parse(merged)
	if err != nil {
		t.Fatal(err)
	}
	if cfg.Hosts == nil || cfg.Hosts.Search("probe.pixiu.test") == nil {
		t.Fatal("mihomo hosts trie has no probe name")
	}
}
