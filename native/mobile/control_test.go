package android

import (
	"encoding/json"
	"net/netip"
	"strings"
	"testing"

	"github.com/metacubex/mihomo/config"
	C "github.com/metacubex/mihomo/constant"
	bridge "github.com/pixiu/mihomo-bridge"
)

const dualProfile = `
ipv6: true
log-level: warning
dns:
  enable: true
  ipv6: true
  nameserver: [1.1.1.1]
proxies:
  - {name: v4, type: http, server: 192.0.2.1, port: 1080, ip-version: ipv4}
  - {name: dual, type: http, server: 192.0.2.2, port: 1080}
proxy-groups:
  - {name: Exit, type: select, proxies: [v4, dual]}
rules:
  - IP-CIDR,192.0.2.0/24,DIRECT,no-resolve
  - MATCH,Exit
`

func runtimeFor(t *testing.T, profile, node string) (string, exitSettings) {
	t.Helper()
	arg, _ := json.Marshal(map[string]string{"Profile": profile, "Node": node})
	raw, opts, err := prepareExit(string(arg))
	if err != nil {
		t.Fatal(err)
	}
	var settings exitSettings
	if err := json.Unmarshal([]byte(opts), &settings); err != nil {
		t.Fatal(err)
	}
	return raw, settings
}

func TestIPv4Exit(t *testing.T) {
	for mode, target := range map[string]string{"rule": "DIRECT", "global": "GLOBAL", "direct": "DIRECT"} {
		t.Run(mode, func(t *testing.T) {
			profile := "mode: " + mode + "\n" + dualProfile
			raw, opts := runtimeFor(t, profile, "v4")
			if !opts.IPv4Only || opts.Mode != mode || opts.Level != "warning" {
				t.Fatalf("wrong settings: %+v", opts)
			}
			rt, err := bridge.ParseSubscription([]byte(raw))
			if err != nil {
				t.Fatal(err)
			}
			cfg, err := config.Parse(rt.YAML)
			if err != nil {
				t.Fatal(err)
			}
			if cfg.General.IPv6 || cfg.DNS.IPv6 || !cfg.DNS.Enable {
				t.Fatal("inconsistent IPv4 settings")
			}
			for dest, want := range map[string]string{"2001:db8::1": "REJECT", "192.0.2.100": target} {
				m := &C.Metadata{DstIP: netip.MustParseAddr(dest)}
				got := ""
				for _, rule := range cfg.Rules {
					if ok, adapter := rule.Match(m, C.RuleMatchHelper{ResolveIP: func() { t.Fatal("unexpected DNS request") }}); ok {
						got = adapter
						break
					}
				}
				if got != want {
					t.Fatalf("%s: got %s, want %s", dest, got, want)
				}
			}
			original, options := runtimeFor(t, profile, "dual")
			if original != profile || options.IPv4Only {
				t.Fatal("IPv4 setting leaked into the dual-stack node")
			}
		})
	}
}

func TestProfileIPv6Disabled(t *testing.T) {
	profile := strings.Replace(dualProfile, "ipv6: true", "ipv6: false", 1)
	_, opts := runtimeFor(t, profile, "dual")
	if !opts.IPv4Only {
		t.Fatal("explicit profile setting ignored")
	}
	raw, _ := runtimeFor(t, "ipv6: false\nproxies: [{name: edge, type: socks5, server: 192.0.2.7, port: 1080}]", "edge")
	if !strings.Contains(raw, "MATCH,Pixiu") || !strings.Contains(raw, "REJECT,no-resolve") {
		t.Fatal("bare feed lost its selector or IPv6 guard")
	}
}
