package bridge

import (
	"strings"
	"testing"

	"github.com/metacubex/mihomo/config"
	"gopkg.in/yaml.v3"
)

func TestMergeRuntimeKeepsSubscriptionDNS(t *testing.T) {
	in := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a]}
rules:
  - DOMAIN-SUFFIX,example.com,Exit
  - MATCH,DIRECT
dns:
  enable: false
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  nameserver:
    - https://dns.example/dns-query
  fallback:
    - 8.8.8.8
  fallback-filter:
    geoip: false
  nameserver-policy:
    '+.keep.example': 1.1.1.1
`)
	out, err := MergeRuntime(in, "", nil, OverlayDNS{
		Resolver: "100.64.0.1",
		Suffixes: []string{"NetBird.cloud", "netbird.cloud"},
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(out), "https://dns.example/dns-query") || !strings.Contains(string(out), "8.8.8.8") {
		t.Fatalf("subscription dns was removed:\n%s", out)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(out, &doc); err != nil {
		t.Fatal(err)
	}
	dns, _ := doc["dns"].(map[string]any)
	if dns["enable"] != true {
		t.Fatalf("enable = %#v", dns["enable"])
	}
	if dns["enhanced-mode"] != "fake-ip" {
		t.Fatalf("enhanced-mode = %#v", dns["enhanced-mode"])
	}
	policy, _ := dns["nameserver-policy"].(map[string]any)
	if policy["+.netbird.cloud"] != "100.64.0.1" {
		t.Fatalf("overlay policy = %#v", policy)
	}
	if policy["+.keep.example"] != "1.1.1.1" {
		t.Fatalf("subscription policy = %#v", policy)
	}
	if _, err := config.Parse(out); err != nil {
		t.Fatal(err)
	}
}

func TestMergeRuntimeOverridesNormalDNS(t *testing.T) {
	in := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
dns:
  enhanced-mode: normal
  nameserver:
    - 1.1.1.1
`)
	out, err := MergeRuntime(in, "", nil, OverlayDNS{})
	if err != nil {
		t.Fatal(err)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(out, &doc); err != nil {
		t.Fatal(err)
	}
	dns, _ := doc["dns"].(map[string]any)
	if dns["enhanced-mode"] != "redir-host" {
		t.Fatalf("enhanced-mode = %#v", dns["enhanced-mode"])
	}
	if _, err := config.Parse(out); err != nil {
		t.Fatal(err)
	}
}
