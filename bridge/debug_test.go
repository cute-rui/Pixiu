package bridge

import (
	"encoding/json"
	"strings"
	"testing"
	"time"

	mlog "github.com/metacubex/mihomo/log"
	"github.com/sirupsen/logrus"
)

func TestDebugCapture(t *testing.T) {
	previous := logrus.GetLevel()
	t.Cleanup(func() { _, _ = DebugCommand("clear") })
	run := func(action, want string) string {
		t.Helper()
		raw, err := DebugCommand(action)
		var response map[string]string
		if err != nil || json.Unmarshal([]byte(raw), &response) != nil || response["debug"] != want {
			t.Fatalf("debug %s: %v", action, err)
		}
		return response["output"]
	}
	run("start", "active")
	logrus.WithField("password", "not-in-report").Trace("netbird-test-marker")
	mlog.Debugln("debug-test-marker")
	var text string
	for i := 0; i < 100; i++ {
		text = run("read", "active")
		if strings.Contains(text, "[Mihomo] debug-test-marker") {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	if !strings.Contains(text, "[Mihomo] debug-test-marker") || !strings.Contains(text, "[NetBird] netbird-test-marker") || strings.Contains(text, "not-in-report") {
		t.Fatal("incomplete capture or structured fields exposed")
	}
	for i := 0; i < 500; i++ {
		recordDebug("debug", "test", strings.Repeat("x", 1024))
	}
	text = run("stop", "stopped")
	if !strings.Contains(text, "buffer full") || len(text) > debugLimit+1024 || logrus.GetLevel() != previous {
		t.Fatal("capture did not stay bounded or restore log level")
	}
	recordDebug("info", "test", "after stop")
	if run("read", "stopped") != text {
		t.Fatal("stopped capture changed")
	}
	if run("clear", "off") != "" {
		t.Fatal("captured events retained")
	}
}

func TestStoppedCaptureReleasesFlowState(t *testing.T) {
	t.Cleanup(func() { _, _ = DebugCommand("clear") })
	_, _ = DebugCommand("start")
	session.Lock()
	appendFlow("info", "Pixiu", "sample", &socketFlow{id: 55})
	session.Unlock()
	once, _ := DebugCommand("stop")
	again, _ := DebugCommand("read")
	if once != again || !strings.Contains(once, "sample · #55") {
		t.Fatal("completed report lost events")
	}
	session.Lock()
	defer session.Unlock()
	if session.lines != nil || session.bytes != 0 || session.stopped == "" {
		t.Fatal("retained per-event state or lost the report")
	}
}
