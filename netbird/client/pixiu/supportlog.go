//go:build android || ios || pixiu_support_test

package pixiu

import (
	"strings"
	"sync"

	log "github.com/sirupsen/logrus"

	"github.com/pixiu/mihomo-bridge"
)

const netbirdLogCap = 200

var (
	netbirdMu    sync.Mutex
	netbirdLines []string
)

func init() {
	log.AddHook(netbirdHook{})
}

type netbirdHook struct{}

func (netbirdHook) Levels() []log.Level {
	return log.AllLevels
}

func (netbirdHook) Fire(entry *log.Entry) error {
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
