package bridge

import (
	"net/netip"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	mlog "github.com/metacubex/mihomo/log"
)

const logCap = 2000

var (
	captureVerbose atomic.Bool
	recent         logRing
	seenMu         sync.Mutex
	seen           = map[string]struct{}{}
	diverted       = map[netip.Addr]struct{}{}
)

// Overwrite just the oldest entry when full. Snapshot the string headers
// under the lock and leave joining potentially long lines to the reader.
type logRing struct {
	mu         sync.Mutex
	lines      [logCap]string
	next, size int
}

func (r *logRing) add(line string) {
	r.mu.Lock()
	r.lines[r.next] = line
	r.next = (r.next + 1) % logCap
	if r.size < logCap {
		r.size++
	}
	r.mu.Unlock()
}

func (r *logRing) snapshot() []string {
	r.mu.Lock()
	defer r.mu.Unlock()
	first := (r.next + logCap - r.size) % logCap
	out := make([]string, r.size)
	n := copy(out, r.lines[first:])
	copy(out[n:], r.lines[:r.next])
	return out
}

func resetSeenIfFull() {
	if len(seen)+len(diverted) > 500 {
		clear(seen)
		clear(diverted)
	}
}

func firstDivert(dst netip.Addr, proto string) (bool, bool) {
	seenMu.Lock()
	defer seenMu.Unlock()
	resetSeenIfFull()
	_, known := diverted[dst]
	if !known {
		diverted[dst] = struct{}{}
	}
	// Bare protocol names never collide with the prefixed noteOnce keys.
	_, logged := seen[proto]
	if proto != "" && !logged {
		seen[proto] = struct{}{}
		return !known, true
	}
	return !known, false
}

// noteOnce records one info line per key. The exit path repeats the same
// dial and the same destination; the ring would otherwise keep only ruleset
// updates and drop the line that says where a flow actually went.
func noteOnce(key, line string) {
	seenMu.Lock()
	resetSeenIfFull()
	if _, ok := seen[key]; ok {
		seenMu.Unlock()
		if capturing.Load() {
			recordDebug("debug", "Pixiu", line)
		}
		return
	}
	seen[key] = struct{}{}
	seenMu.Unlock()
	// Infoln treats the first argument as a format string.
	mlog.Infoln("%s", line)
}

// The upstream event subscription receives DEBUG before the print filter.
func SetLogLevel(level mlog.LogLevel) {
	captureVerbose.Store(level == mlog.DEBUG)
	mlog.SetLevel(level)
}

func init() {
	mlog.SetLevel(mlog.INFO)
	sub := mlog.Subscribe()
	go func() {
		for event := range sub {
			if event.LogLevel >= mlog.SILENT {
				continue
			}
			if capturing.Load() {
				source := "Mihomo"
				if strings.HasPrefix(event.Payload, "pixiu ") {
					source = "Pixiu"
				}
				recordDebug(event.LogLevel.String(), source, event.Payload)
			}
			if event.LogLevel < mlog.INFO && !captureVerbose.Load() {
				continue
			}
			at := time.Now().Format("15:04:05.000Z07:00")
			line := at + " " + event.LogLevel.String() + " " + strings.TrimSpace(event.Payload)
			recent.add(line)
		}
	}()
}

// Logs is the recent Mihomo core log, one line per event, oldest first.
func Logs() string {
	return strings.Join(recent.snapshot(), "\n")
}
