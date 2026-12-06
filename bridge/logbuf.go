package bridge

import (
	"strings"
	"sync"

	mlog "github.com/metacubex/mihomo/log"
)

const logCap = 200

var (
	logMu    sync.Mutex
	logLines []string
)

func init() {
	mlog.SetLevel(mlog.INFO)
	sub := mlog.Subscribe()
	go func() {
		for event := range sub {
			if event.LogLevel < mlog.INFO || event.LogLevel >= mlog.SILENT {
				continue
			}
			line := event.LogLevel.String() + " " + strings.TrimSpace(event.Payload)
			logMu.Lock()
			logLines = append(logLines, line)
			if len(logLines) > logCap {
				logLines = append([]string(nil), logLines[len(logLines)-logCap:]...)
			}
			logMu.Unlock()
		}
	}()
}

// Logs is the recent Mihomo core log, one line per event, oldest first.
func Logs() string {
	logMu.Lock()
	defer logMu.Unlock()
	return strings.Join(logLines, "\n")
}
