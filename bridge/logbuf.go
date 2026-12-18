package bridge

import (
	"strings"
	"sync"
	"time"

	mlog "github.com/metacubex/mihomo/log"
)

const logCap = 2000

var (
	logMu    sync.Mutex
	logLines []string
	seenMu   sync.Mutex
	seen     = map[string]struct{}{}
)

// noteOnce records one info line per key. The exit path repeats the same
// dial and the same destination; the ring would otherwise keep only ruleset
// updates and drop the line that says where a flow actually went.
func noteOnce(key, line string) {
	seenMu.Lock()
	if len(seen) > 500 {
		seen = map[string]struct{}{}
	}
	if _, ok := seen[key]; ok {
		seenMu.Unlock()
		return
	}
	seen[key] = struct{}{}
	seenMu.Unlock()
	// Infoln treats the first argument as a format string.
	mlog.Infoln("%s", line)
}

func init() {
	mlog.SetLevel(mlog.INFO)
	sub := mlog.Subscribe()
	go func() {
		for event := range sub {
			if event.LogLevel < mlog.INFO || event.LogLevel >= mlog.SILENT {
				continue
			}
			at := time.Now().Format("15:04:05.000Z07:00")
			line := at + " " + event.LogLevel.String() + " " + strings.TrimSpace(event.Payload)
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
