package bridge

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	mlog "github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
)

func TestSavedProfileWinsOverInFlightSRVRefresh(t *testing.T) {
	t.Cleanup(func() { hostOwnsProfile.Store(false) })
	e := &Engine{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		UseSavedProfile()
		w.Write([]byte("proxies: []"))
	}))
	defer server.Close()
	if _, err := e.UpdateSubscription(context.Background(), server.URL); err != errSavedProfile {
		t.Fatalf("late SRV result must not be applied: %v", err)
	}
	if _, err := e.UpdateSubscription(context.Background(), "invalid URL"); err != errSavedProfile {
		t.Fatalf("SRV refresh must not start with a saved profile: %v", err)
	}
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(e.Stop)
	if _, err := e.ApplySubscription([]byte("proxies: [{name: local, type: http, server: 127.0.0.1, port: 8080}]"), ""); err != nil || !e.hasNode("local") {
		t.Fatalf("explicit import failed: %v", err)
	}
}

func TestSelectUsesProfileGroupWithoutRestarting(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
  - {name: b, type: ss, server: 100.64.0.3, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a, b]}
rules:
  - DOMAIN-SUFFIX,example.com,Exit
  - MATCH,DIRECT
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	e.SetProtectFunc(func(int) bool { return true })
	e.SetUnderlay("nb0", []string{"8.8.8.8:51820", "100.64.0.9:1"})
	if err := e.Select("b"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "b" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
	proxy, ok := tunnel.Proxies()["Exit"]
	if !ok {
		t.Fatal("Exit group was not loaded")
	}
	selector, ok := proxy.Adapter().(outboundgroup.SelectAble)
	if !ok {
		t.Fatal("Exit is not selectable")
	}
	_ = selector
	now, ok := proxy.Adapter().(interface{ Now() string })
	if !ok || now.Now() != "b" {
		t.Fatalf("group now = %v ok=%v", proxy.Adapter(), ok)
	}
	routes := e.ExcludedRoutes()
	if !strings.Contains(routes, "8.8.8.8/32") || strings.Contains(routes, "100.64") {
		t.Fatalf("excluded routes = %q", routes)
	}

	_, err := e.ApplySubscription([]byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a]}
rules:
  - MATCH,Exit
`), "b")
	if err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "" {
		t.Fatalf("selected after reload = %s", e.SelectedNode())
	}
	notice := e.TakeNotice()
	if notice != "gone:b" {
		t.Fatalf("notice = %q", notice)
	}
	if e.TakeNotice() != "" {
		t.Fatal("notice was not cleared")
	}
}

func TestSelectAllowsPublicServer(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	body := []byte(`
proxies:
  - {name: pub, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: secret}
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	e.SetProtectFunc(func(int) bool { return true })
	if err := e.Select("pub"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "pub" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
}

func TestSelectSwitchDoesNotCloseSniffer(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	e.SetProtectFunc(func(int) bool { return true })
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 100.64.0.2, port: 1, cipher: aes-128-gcm, password: secret}
  - {name: b, type: ss, server: 100.64.0.3, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a, b]}
rules:
  - MATCH,Exit
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	const marker = "pixiu-select-switch-marker"
	mlog.Infoln(marker)
	waitForLog(t, marker)
	e.SetUnderlay("nb0", []string{"9.9.9.9:51820"})
	if err := e.Select("b"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "b" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
	proxy, ok := tunnel.Proxies()["Exit"]
	if !ok {
		t.Fatal("Exit group was not loaded")
	}
	now, ok := proxy.Adapter().(interface{ Now() string })
	if !ok || now.Now() != "b" {
		t.Fatalf("group now = %v ok=%v", proxy.Adapter(), ok)
	}
	const done = "pixiu-select-switch-done"
	mlog.Infoln(done)
	logs := waitForLog(t, done)
	start := strings.Index(logs, marker)
	end := strings.Index(logs, done)
	if start < 0 || end < start {
		t.Fatalf("log window = %q", logs)
	}
	if strings.Contains(logs[start:end], "Sniffer is closed") {
		t.Fatalf("select closed the sniffer:\n%s", logs[start:end])
	}
}

func TestSelectRefusesWhenEgressMissing(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	SetPhysicalInterface("")
	t.Cleanup(func() { SetPhysicalInterface("") })
	e := &Engine{}
	t.Cleanup(e.Stop)
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a]}
rules:
  - MATCH,Exit
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	if err := e.Select("a"); err == nil {
		t.Fatal("select without egress succeeded")
	}
	if got := e.SelectedNode(); got != "" {
		t.Fatalf("selected = %q", got)
	}
}

func TestSelectUsesPhysicalInterface(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	SetPhysicalInterface("en0")
	t.Cleanup(func() { SetPhysicalInterface("") })
	e := &Engine{}
	t.Cleanup(e.Stop)
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: secret}
  - {name: b, type: ss, server: 1.0.0.1, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a, b]}
rules:
  - MATCH,Exit
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	if err := e.Select("b"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "b" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
	proxy, ok := tunnel.Proxies()["Exit"]
	if !ok {
		t.Fatal("Exit group was not loaded")
	}
	now, ok := proxy.Adapter().(interface{ Now() string })
	if !ok || now.Now() != "b" {
		t.Fatalf("group now = %v ok=%v", proxy.Adapter(), ok)
	}
}

func TestSubscriptionListenersStayClosed(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	body := []byte(`
mixed-port: 1080
port: 7890
socks-port: 7891
allow-lan: true
dns:
  enable: true
  listen: 0.0.0.0:1053
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  nameserver:
    - 1.1.1.1
proxies:
  - {name: a, type: ss, server: 127.0.0.1, port: 1, cipher: aes-128-gcm, password: secret}
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	logs := Logs()
	if strings.Contains(logs, "listening at") || strings.Contains(logs, ":1080") || strings.Contains(logs, ":1053") {
		t.Fatalf("subscription listeners started:\n%s", logs)
	}
}

func TestOverlayDNSDoesNotReload(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	e.SetProtectFunc(func(int) bool { return true })
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: secret}
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	if err := e.Select("a"); err != nil {
		t.Fatal(err)
	}
	const marker = "pixiu-overlay-dns-marker"
	mlog.Infoln(marker)
	waitForLog(t, marker)
	if err := e.SetOverlayDNS("100.64.0.1", []string{"netbird.local"}); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "a" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
	const done = "pixiu-overlay-dns-done"
	mlog.Infoln(done)
	logs := waitForLog(t, done)
	start := strings.Index(logs, marker)
	end := strings.Index(logs, done)
	if start < 0 || end < start {
		t.Fatalf("log window = %q", logs)
	}
	if strings.Contains(logs[start:end], "Start initial configuration") {
		t.Fatalf("overlay dns reloaded mihomo:\n%s", logs[start:end])
	}
}

func TestRepeatApplyDoesNotReload(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	e.SetProtectFunc(func(int) bool { return true })
	body := []byte(`
proxies:
  - {name: a, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: secret}
proxy-groups:
  - {name: Exit, type: select, proxies: [a]}
rules:
  - MATCH,Exit
`)
	if _, err := e.ApplySubscription(body, ""); err != nil {
		t.Fatal(err)
	}
	if err := e.Select("a"); err != nil {
		t.Fatal(err)
	}
	const marker = "pixiu-repeat-apply-marker"
	mlog.Infoln(marker)
	waitForLog(t, marker)
	if _, err := e.ApplySubscription(body, "a"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "a" {
		t.Fatalf("selected = %s", e.SelectedNode())
	}
	const done = "pixiu-repeat-apply-done"
	mlog.Infoln(done)
	logs := waitForLog(t, done)
	start := strings.Index(logs, marker)
	end := strings.Index(logs, done)
	if start < 0 || end < start {
		t.Fatalf("log window = %q", logs)
	}
	window := logs[start:end]
	if strings.Contains(window, "Start initial configuration") || strings.Contains(window, "Sniffer is closed") {
		t.Fatalf("repeat apply reloaded mihomo:\n%s", window)
	}
}

func waitForLog(t *testing.T, needle string) string {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for {
		logs := Logs()
		if strings.Contains(logs, needle) {
			return logs
		}
		if time.Now().After(deadline) {
			t.Fatalf("log buffer missing %q: %q", needle, Logs())
		}
		time.Sleep(20 * time.Millisecond)
	}
}

func TestLogsRecordCoreEvents(t *testing.T) {
	mlog.Infoln("pixiu-log-probe")
	deadline := time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		if strings.Contains(Logs(), "pixiu-log-probe") {
			return
		}
		time.Sleep(20 * time.Millisecond)
	}
	t.Fatalf("log buffer = %q", Logs())
}

func TestSubscriptionReuseRetainsNeitherYAMLNorStaleUnderlay(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	e.SetProtectFunc(func(int) bool { return true })
	raw := []byte("proxies: [{name: test, type: http, server: 192.0.2.4, port: 8080}]")
	apply := func() {
		t.Helper()
		if _, err := e.ApplySubscription(raw, "test"); err != nil {
			t.Fatal(err)
		}
		if e.SelectedNode() != "test" || e.runtime == nil || e.runtime.YAML != nil {
			t.Fatal("the node should remain selectable without retaining the document")
		}
	}
	apply()
	first := e.runtime
	e.Clear()
	apply()
	if e.runtime != first {
		t.Fatal("rebuilt identical configuration")
	}
	e.SetUnderlay("", []string{"1.1.1.1:1234"})
	apply()
	if e.runtime == first {
		t.Fatal("underlay change ignored")
	}
	old := e.applied
	if err := e.SetOverlayDNS("100.64.0.254", []string{"mesh.internal"}); err != nil {
		t.Fatal(err)
	}
	apply()
	if old == e.applied {
		t.Fatal("resolver change ignored")
	}
}
