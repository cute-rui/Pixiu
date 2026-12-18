package bridge

import (
	"context"
	"encoding/base64"
	"net/netip"
	"strings"
	"testing"
	"time"

	"github.com/metacubex/mihomo/component/dialer"
	"github.com/metacubex/mihomo/config"
	"gopkg.in/yaml.v3"
)

func TestBuildRuntimeUsesFirstSelectGroup(t *testing.T) {
	raw := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1}
  - {name: b, type: vmess, server: 100.64.0.3, port: 2}
proxy-groups:
  - {name: Other, type: url-test, proxies: [a]}
  - {name: Exit, type: select, proxies: [b, a]}
  - {name: Later, type: select, proxies: [a]}
rules:
  - MATCH,Exit
`)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if rt.Group != "Exit" {
		t.Fatalf("group = %s", rt.Group)
	}
	if len(rt.Nodes) != 2 || rt.Nodes[0].Name != "b" || rt.Nodes[1].Name != "a" {
		t.Fatalf("nodes = %+v", rt.Nodes)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(rt.YAML, &doc); err != nil {
		t.Fatal(err)
	}
	tun := doc["tun"].(map[string]any)
	if tun["auto-route"] != false || tun["stack"] != "gvisor" {
		t.Fatalf("tun = %#v", tun)
	}
}

func TestBuildRuntimePixiuFallback(t *testing.T) {
	raw := []byte(`
proxies:
  - {name: one, type: trojan, server: 100.64.0.8, port: 443}
  - {name: two, type: vless, server: peer.mesh, port: 443}
`)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if rt.Group != "Pixiu" {
		t.Fatalf("group = %s", rt.Group)
	}
	if len(rt.Nodes) != 2 {
		t.Fatalf("nodes = %+v", rt.Nodes)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(rt.YAML, &doc); err != nil {
		t.Fatal(err)
	}
	rules, _ := doc["rules"].([]any)
	if len(rules) != 1 || rules[0] != "MATCH,Pixiu" {
		t.Fatalf("rules = %#v", doc["rules"])
	}
}

func TestBuildRuntimeBase64(t *testing.T) {
	yamlDoc := []byte("proxies:\n  - {name: a, type: socks5, server: 100.64.0.9, port: 1080}\n")
	wrapped := []byte(base64.StdEncoding.EncodeToString(yamlDoc))
	rt, err := ParseSubscription(wrapped)
	if err != nil {
		t.Fatal(err)
	}
	if rt.Group != "Pixiu" || rt.Nodes[0].Type != "socks5" {
		t.Fatalf("runtime = %+v", rt)
	}
}

func TestBuildRuntimeInvalid(t *testing.T) {
	if _, err := ParseSubscription([]byte("::: not yaml")); err == nil {
		t.Fatal("expected invalid subscription")
	}
}

func TestBuildRuntimeKeepsProvidersAndGeoRules(t *testing.T) {
	raw := []byte(`
external-ui: ui
external-ui-name: dashboard
external-ui-url: https://example.invalid/ui.zip
proxies:
  - {name: exit, type: ss, server: 100.64.0.8, port: 443}
proxy-groups:
  - name: Empty
    type: select
    proxies: []
  - name: Proxy
    type: select
    proxies: [exit]
    use: [remote-set]
proxy-providers:
  remote-set: {type: http, url: https://example.invalid/providers}
rule-providers:
  geos: {type: http, url: https://example.invalid/rules}
sub-rules:
  extra: []
rules:
  - GEOIP,CN,DIRECT
  - RULE-SET,geos,DIRECT
  - MATCH,Proxy
`)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if rt.Group != "Proxy" || len(rt.Nodes) != 1 || rt.Nodes[0].Name != "exit" {
		t.Fatalf("runtime %+v", rt)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(rt.YAML, &doc); err != nil {
		t.Fatal(err)
	}
	if _, ok := doc["proxy-providers"]; !ok {
		t.Fatal("proxy-providers were removed")
	}
	for _, key := range []string{"external-ui", "external-ui-name", "external-ui-url"} {
		if _, found := doc[key]; found {
			t.Fatalf("runtime retained dashboard setting %s", key)
		}
	}
	if _, ok := doc["rule-providers"]; !ok {
		t.Fatal("rule-providers were removed")
	}
	if _, ok := doc["sub-rules"]; !ok {
		t.Fatal("sub-rules were removed")
	}
	rules, _ := doc["rules"].([]any)
	if len(rules) != 3 || rules[0] != "GEOIP,CN,DIRECT" || rules[1] != "RULE-SET,geos,DIRECT" || rules[2] != "MATCH,Proxy" {
		t.Fatalf("rules %#v", doc["rules"])
	}
	groups, _ := doc["proxy-groups"].([]any)
	var proxy map[string]any
	for _, item := range groups {
		group, _ := item.(map[string]any)
		if group["name"] == "Proxy" {
			proxy = group
		}
	}
	if proxy == nil {
		t.Fatal("Proxy group missing")
	}
	if _, ok := proxy["use"]; !ok {
		t.Fatal("provider use was removed")
	}
}

func TestBuildRuntimeKeepsProfileRulesAndEveryProxy(t *testing.T) {
	raw := []byte(`
mode: global
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1}
  - {name: c, type: ss, server: 100.64.0.4, port: 1}
proxy-groups:
  - {name: Exit, type: select, proxies: [a]}
rules:
  - DOMAIN-SUFFIX,example.com,Exit
  - MATCH,DIRECT
`)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if len(rt.Nodes) != 2 || rt.Nodes[0].Name != "a" || rt.Nodes[1].Name != "c" {
		t.Fatalf("nodes = %+v", rt.Nodes)
	}
	var doc map[string]any
	if err := yaml.Unmarshal(rt.YAML, &doc); err != nil {
		t.Fatal(err)
	}
	if doc["mode"] != "rule" {
		t.Fatalf("mode = %#v", doc["mode"])
	}
	rules, _ := doc["rules"].([]any)
	if len(rules) != 2 || rules[0] != "DOMAIN-SUFFIX,example.com,Exit" || rules[1] != "MATCH,DIRECT" {
		t.Fatalf("rules = %#v", rules)
	}
	groups, _ := doc["proxy-groups"].([]any)
	group, _ := groups[0].(map[string]any)
	names, _ := group["proxies"].([]any)
	if len(names) != 2 || names[1] != "c" {
		t.Fatalf("group proxies = %#v", names)
	}
}

func TestBuildRuntimeNoProxies(t *testing.T) {
	raw := []byte("proxies: []\nrules:\n  - MATCH,DIRECT\n")
	if _, err := ParseSubscription(raw); err == nil || !strings.Contains(err.Error(), "no proxies") {
		t.Fatalf("err = %v", err)
	}
}

func TestParsePinnedMihomo(t *testing.T) {
	raw := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
`)
	rt, err := ParseSubscription(raw)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := config.Parse(rt.YAML); err != nil {
		t.Fatalf("mihomo %s rejected runtime config: %v", MihomoVersion, err)
	}
}

func TestDialHookNilWithoutProtectOrInterface(t *testing.T) {
	installDialHook(nil, nil, "")
	t.Cleanup(clearDialHook)
	if dialer.DefaultSocketHook != nil {
		t.Fatal("nil protect and empty interface installed a socket hook")
	}
}

func TestDialHookNamedInterfaceDoesNotProtectStay(t *testing.T) {
	var protected int
	extra := []netip.Prefix{
		netip.MustParsePrefix("8.0.0.0/9"),
		netip.MustParsePrefix("0.0.0.0/0"),
	}
	installDialHook(extra, func(int) bool {
		protected++
		return true
	}, "pixiu-no-iface")
	t.Cleanup(clearDialHook)
	if dialer.DefaultSocketHook == nil {
		t.Fatal("named interface left the socket hook unset")
	}
	conn := &recordConn{fd: 99}
	if err := dialer.DefaultSocketHook("tcp", "100.64.0.0:443", conn); err != nil || protected != 0 || conn.called {
		t.Fatalf("100.64.0.0 was protected: err=%v protected=%d called=%v", err, protected, conn.called)
	}
	if err := dialer.DefaultSocketHook("tcp", "8.8.8.8:53", conn); err != nil || protected != 0 || conn.called {
		t.Fatalf("non-default network was protected: err=%v protected=%d called=%v", err, protected, conn.called)
	}
	public := &recordConn{fd: 99}
	if err := dialer.DefaultSocketHook("tcp", "1.1.1.1:443", public); err == nil || protected != 0 {
		t.Fatalf("public dial stayed in the tunnel: err=%v protected=%d", err, protected)
	}
}

func TestDirectDialIsProtected(t *testing.T) {
	var protected bool
	installDialHook(nil, func(fd int) bool {
		protected = true
		return true
	}, "")
	t.Cleanup(clearDialHook)
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	_, _ = dialer.DialContext(ctx, "tcp", "203.0.113.1:9")
	if !protected {
		t.Fatal("direct dial was not excluded from the tunnel")
	}
}

type recordConn struct {
	called bool
	fd     uintptr
}

func (c *recordConn) Control(f func(uintptr)) error {
	c.called = true
	f(c.fd)
	return nil
}

func (c *recordConn) Read(func(uintptr) bool) error  { return nil }
func (c *recordConn) Write(func(uintptr) bool) error { return nil }

func TestPublicDialIsProtected(t *testing.T) {
	conn := &recordConn{fd: 7}
	var got int
	err := controlSocket("tcp", "203.0.113.1:443", conn, nil, func(fd int) bool {
		got = fd
		return true
	}, "")
	if err != nil {
		t.Fatal(err)
	}
	if !conn.called || got != 7 {
		t.Fatalf("protect called=%v fd=%d", conn.called, got)
	}
}

func TestOverlayDialIsNotProtected(t *testing.T) {
	conn := &recordConn{fd: 7}
	err := controlSocket("tcp", "100.64.0.8:443", conn, nil, func(int) bool {
		t.Fatal("overlay dial was protected")
		return true
	}, "")
	if err != nil {
		t.Fatal(err)
	}
	if conn.called {
		t.Fatal("overlay dial touched the socket")
	}
	conn6 := &recordConn{fd: 8}
	if err := controlSocket("tcp", "[fd12::1]:443", conn6, nil, func(int) bool {
		t.Fatal("ULA dial was protected")
		return true
	}, ""); err != nil {
		t.Fatal(err)
	}
	if conn6.called {
		t.Fatal("ULA dial touched the socket")
	}
}

func TestDialFailClosed(t *testing.T) {
	overlay := []string{"100.64.0.8", "fd12::1", "100.127.255.255"}
	closed := []string{"1.1.1.1", "8.8.8.8", "2001:db8::1", "192.168.1.1"}
	for _, s := range overlay {
		addr := netip.MustParseAddr(s)
		if !AllowDial(addr, nil) {
			t.Fatalf("overlay %s was refused", s)
		}
		if err := ValidateServer(s, nil); err != nil {
			t.Fatalf("validate %s: %v", s, err)
		}
	}
	for _, s := range closed {
		addr := netip.MustParseAddr(s)
		if AllowDial(addr, nil) {
			t.Fatalf("non-overlay %s was allowed", s)
		}
		if err := ValidateServer(s, nil); err == nil {
			t.Fatalf("validate %s: expected refusal", s)
		}
	}
	if err := ValidateServer("peer.example", nil); err != nil {
		t.Fatalf("hostname should be checked at dial time: %v", err)
	}
	if !AllowDial(netip.MustParseAddr("127.0.0.1"), nil) {
		t.Fatal("loopback should stay reachable")
	}
}
