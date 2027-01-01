package android

import (
	"encoding/json"
	"github.com/metacubex/mihomo/tunnel/statistic"
	"net/netip"
	"strconv"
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

func TestDiscoverWithoutTunnel(t *testing.T) {
	for _, tc := range []struct{ management, kind, host string }{
		{"https://192.0.2.1:443", "missing", ""},
		{"https://Mesh.Example.org:9443/nb", "transient", "mesh.example.org"},
	} {
		var out bridge.ProfileResult
		if err := json.Unmarshal([]byte(PixiuDiscover(tc.management, "", nil)), &out); err != nil || out.Kind != tc.kind || out.Host != tc.host || len(out.URLs) != 0 {
			t.Fatalf("unexpected lookup: %+v (%v)", out, err)
		}
	}
}

type testTracker struct {
	statistic.Tracker
	id   string
	info statistic.TrackerInfo
}

func (t *testTracker) ID() string                   { return t.id }
func (t *testTracker) Info() *statistic.TrackerInfo { return &t.info }

func seedConnections(t testing.TB) {
	m := statistic.DefaultManager
	for i := 0; i < 200; i++ {
		c := &testTracker{id: "test-" + strconv.Itoa(i), info: statistic.TrackerInfo{
			Metadata: &C.Metadata{Host: "example.org", DstPort: 443}, Rule: "Match", Chain: C.Chain{"Proxy"},
		}}
		m.Join(c)
		t.Cleanup(func() { m.Leave(c) })
	}
}

func TestTrafficWithoutDetails(t *testing.T) {
	seedConnections(t)
	read := func(op string) map[string]any {
		raw, err := PixiuControl(op, "")
		var data map[string]any
		if err != nil || json.Unmarshal([]byte(raw), &data) != nil {
			t.Fatalf("%s: %v", op, err)
		}
		return data
	}
	all, summary := read("connections"), read("traffic")
	if len(summary) != 3 || summary["count"] != float64(len(all["connections"].([]any))) || summary["uploadTotal"] != all["uploadTotal"] || summary["downloadTotal"] != all["downloadTotal"] {
		t.Fatalf("mismatched counters: %v", summary)
	}
}

func BenchmarkTraffic(b *testing.B) {
	seedConnections(b)
	b.Run("full-snapshot", func(b *testing.B) {
		var raw string
		for b.Loop() {
			buf, err := json.Marshal(statistic.DefaultManager.Snapshot())
			if err != nil {
				b.Fatal(err)
			}
			raw = string(buf)
		}
		b.ReportMetric(float64(len(raw)), "bytes/response")
	})
	for _, op := range []string{"connections", "traffic"} {
		b.Run(op, func(b *testing.B) {
			var raw string
			for b.Loop() {
				var err error
				raw, err = PixiuControl(op, "")
				if err != nil {
					b.Fatal(err)
				}
			}
			b.ReportMetric(float64(len(raw)), "bytes/response")
		})
	}
}

func TestLocalGroupsFollowDevice(t *testing.T) {
	const groups = `[{"domains":["api.example.org"],"target":"proxy","exact":true,"enabled":true},{"domains":["example.org"],"target":"reject","exact":false,"enabled":true}]`
	for _, node := range []string{"dual", "v4"} {
		arg, _ := json.Marshal(map[string]string{"Profile": dualProfile, "Node": node, "LocalRules": groups})
		raw, settings, err := prepareExit(string(arg))
		var opts exitSettings
		if err != nil || json.Unmarshal([]byte(settings), &opts) != nil || opts.LocalRules != groups || strings.Contains(raw, "example.org") {
			t.Fatalf("local groups must be separate from the profile: %v", err)
		}
	}
	if _, err := PixiuControl("local-rules", groups); err != nil {
		t.Fatal(err)
	}
	if _, err := PixiuControl("local-rules", `[{"domains":["example.org,MATCH"],"target":"proxy","enabled":true}]`); err == nil {
		t.Fatal("unsafe domain accepted")
	}
	if _, err := PixiuControl("local-rules", "[]"); err != nil {
		t.Fatal(err)
	}
}

func TestMobileConnectionFieldsAndSize(t *testing.T) {
	seedConnections(t)
	c := statistic.DefaultManager.Get("test-150").Info()
	c.Metadata.SrcIP = netip.MustParseAddr("100.64.0.1")
	c.Metadata.DstIP = netip.MustParseAddr("192.0.2.7")
	c.Metadata.SrcPort = 42522
	c.Metadata.Process = "example"
	c.DownloadTotal.Add(44)
	c.UploadTotal.Add(89)
	raw, err := PixiuControl("connections", "")
	full, fullErr := json.Marshal(statistic.DefaultManager.Snapshot())
	if err != nil || fullErr != nil || len(raw)*2 >= len(full) {
		t.Fatalf("connection response = %d, full snapshot = %d, errors: %v %v", len(raw), len(full), err, fullErr)
	}
	var result mobileConnections
	if err := json.Unmarshal([]byte(raw), &result); err != nil || len(result.Connections) != 200 {
		t.Fatalf("missing rows: %v", err)
	}
	for _, row := range result.Connections {
		if row.ID != "test-150" {
			continue
		}
		m := row.Metadata
		if m.Host != "example.org" || m.Port != 443 || m.Process != "example" || m.Destination != "192.0.2.7" ||
			m.Source != "100.64.0.1" || m.SourcePort != 42522 || row.Download != 44 || row.Upload != 89 || row.Rule != "Match" ||
			len(row.Chains) != 1 || row.Chains[0] != "Proxy" {
			t.Fatalf("missing searchable or visible fields: %+v", row)
		}
		return
	}
	t.Fatal("connection ID needed for close not found")
}

func TestNodeRejectsInvalidProxy(t *testing.T) {
	out, err := PixiuControl("test-node", `{"name":"empty","type":"ss","password":"not-for-logs"}`)
	if err != nil || out != `{"failed":"response"}` {
		t.Fatal("expected safe failure without a direct probe")
	}
}
