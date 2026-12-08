package bridge

import (
	"strings"
	"testing"

	"gopkg.in/yaml.v3"
)

func TestMergeRuntimeExcludesPublicEndpointsOnly(t *testing.T) {
	in := []byte(`
mode: rule
proxies:
  - {name: overlay, type: ss, server: 100.64.0.8, port: 443}
  - {name: public, type: ss, server: 1.1.1.1, port: 443}
  - {name: named, type: ss, server: peer.mesh, port: 443}
rules:
  - DOMAIN,example,DIRECT
  - MATCH,Pixiu
tun:
  enable: false
`)
	out, err := MergeRuntime(in, "nb0", []string{
		"8.8.8.8:51820",
		"1.2.3.4:443",
		"100.64.0.9:51820",
		"fd12::1:51820",
		"2001:db8::1",
		"relay.example:443",
	}, OverlayDNS{})
	if err != nil {
		t.Fatal(err)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(out, &doc); err != nil {
		t.Fatal(err)
	}
	rules, _ := doc["rules"].([]any)
	joined := make([]string, len(rules))
	for i, rule := range rules {
		joined[i], _ = rule.(string)
	}
	text := strings.Join(joined, "\n")
	for _, want := range []string{
		"IP-CIDR,1.2.3.4/32,DIRECT,no-resolve",
		"IP-CIDR,8.8.8.8/32,DIRECT,no-resolve",
		"IP-CIDR,2001:db8::1/128,DIRECT,no-resolve",
	} {
		if !strings.Contains(text, want) {
			t.Fatalf("missing %s in %s", want, text)
		}
	}
	if strings.Contains(text, "100.64.0.9") || strings.Contains(text, "fd12::1") {
		t.Fatalf("overlay address was excluded: %s", text)
	}
	if joined[0] != "DOMAIN,example,DIRECT" {
		t.Fatalf("profile rule moved: %#v", joined)
	}
	match := len(joined) - 1
	for i, rule := range joined {
		if strings.HasPrefix(rule, "MATCH") {
			match = i
		}
	}
	for i, rule := range joined {
		if strings.HasPrefix(rule, "IP-CIDR,") && i > match {
			t.Fatalf("DIRECT exclude %s is after MATCH", rule)
		}
	}
	tun, _ := doc["tun"].(map[string]any)
	excluded := strings.Join(stringList(tun["route-exclude-address"]), "\n")
	if strings.Contains(excluded, "100.64") || strings.Contains(excluded, "fd12") {
		t.Fatalf("overlay route exclude: %s", excluded)
	}
	if !strings.Contains(excluded, "8.8.8.8/32") {
		t.Fatalf("public route exclude missing: %s", excluded)
	}
	proxies, _ := doc["proxies"].([]any)
	overlay, _ := proxies[0].(map[string]any)
	public, _ := proxies[1].(map[string]any)
	named, _ := proxies[2].(map[string]any)
	if overlay["interface-name"] != "nb0" {
		t.Fatalf("overlay interface = %#v", overlay["interface-name"])
	}
	if _, ok := public["interface-name"]; ok {
		t.Fatalf("public proxy pinned: %#v", public["interface-name"])
	}
	if _, ok := named["interface-name"]; ok {
		t.Fatalf("hostname proxy pinned: %#v", named["interface-name"])
	}
	cidrs := ExcludedCIDRs([]string{"8.8.8.8:1", "100.64.0.1:1", "fd00::2"})
	if len(cidrs) != 1 || cidrs[0] != "8.8.8.8/32" {
		t.Fatalf("cidrs = %#v", cidrs)
	}
}
