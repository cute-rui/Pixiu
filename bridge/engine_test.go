package bridge

import (
	"strings"
	"testing"
	"time"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	mlog "github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
)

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
	if err := e.Select("pub"); err != nil {
		t.Fatal(err)
	}
	if e.SelectedNode() != "pub" {
		t.Fatalf("selected = %s", e.SelectedNode())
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
