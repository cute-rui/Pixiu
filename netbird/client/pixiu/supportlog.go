//go:build android || ios || pixiu_support_test

package pixiu

import (
	"runtime"
	"strings"
	"sync"

	log "github.com/sirupsen/logrus"

	"github.com/pixiu/mihomo-bridge"
)

const netbirdLogCap = 800

var (
	netbirdMu    sync.Mutex
	netbirdLines []string
)

func init() {
	// Mihomo prints into the process-wide logrus logger, and this hook would
	// otherwise keep a second copy. The clash section already has those lines.
	// Mark them first so the NetBird ring keeps the handshake.
	log.AddHook(clashDupHook{})
	log.AddHook(netbirdHook{})
}

type clashDupHook struct{}

func (clashDupHook) Levels() []log.Level {
	return log.AllLevels
}

func (clashDupHook) Fire(entry *log.Entry) error {
	if fromMihomoLog() {
		if entry.Data == nil {
			entry.Data = log.Fields{}
		}
		entry.Data["pixiuClash"] = true
	}
	return nil
}

func fromMihomoLog() bool {
	var pcs [24]uintptr
	n := runtime.Callers(1, pcs[:])
	frames := runtime.CallersFrames(pcs[:n])
	for {
		frame, more := frames.Next()
		if strings.Contains(frame.Function, "github.com/metacubex/mihomo/") {
			return true
		}
		if !more {
			return false
		}
	}
}

type netbirdHook struct{}

func (netbirdHook) Levels() []log.Level {
	return log.AllLevels
}

func (netbirdHook) Fire(entry *log.Entry) error {
	if entry.Data["pixiuClash"] != nil {
		return nil
	}
	line, err := entry.String()
	if err != nil {
		return nil
	}
	line = strings.TrimSpace(line)
	if line == "" {
		return nil
	}
	netbirdMu.Lock()
	netbirdLines = append(netbirdLines, line)
	if len(netbirdLines) > netbirdLogCap {
		netbirdLines = append([]string(nil), netbirdLines[len(netbirdLines)-netbirdLogCap:]...)
	}
	netbirdMu.Unlock()
	return nil
}

// SupportLog is the Clash core log and the recent NetBird log, oldest first.
func SupportLog() string {
	clash := bridge.Logs()
	netbirdMu.Lock()
	netbird := strings.Join(netbirdLines, "\n")
	netbirdMu.Unlock()

	var b strings.Builder
	b.WriteString("# clash\n")
	b.WriteString(clash)
	if clash != "" && !strings.HasSuffix(clash, "\n") {
		b.WriteByte('\n')
	}
	b.WriteString("\n# netbird\n")
	b.WriteString(netbird)
	return b.String()
}
