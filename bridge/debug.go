package bridge

import (
	"encoding/json"
	"errors"
	"fmt"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/sirupsen/logrus"
)

// Android can save large reports via the document picker. Keep the smaller
// limit for the iOS extension's response.
const debugLimit = 360 * 1024
const androidDebugLimit = 2 * 1024 * 1024

var capturing atomic.Bool
var attachDebug sync.Once

type debugLine struct {
	header, text string
	flow         *socketFlow
}

func (line debugLine) size() int {
	if line.flow != nil {
		return len(line.header) + len(line.text) + 196
	}
	return len(line.header) + len(line.text) + 1
}

var session struct {
	sync.Mutex
	lines                 []debugLine
	stopped               string
	bytes, dropped, limit int
	deadline              *time.Timer
	previous              logrus.Level
}

type debugHook struct{}

func (debugHook) Levels() []logrus.Level { return logrus.AllLevels }
func (debugHook) Fire(e *logrus.Entry) error {
	if capturing.Load() && e.Data["pixiuClash"] == nil {
		// No structured fields: these can contain credentials or config dumps.
		recordDebug(e.Level.String(), "NetBird", e.Message)
	}
	return nil
}

func appendDebug(level, source, msg string) {
	var flow *socketFlow
	if t := owners.Load(); t != nil && source == "Mihomo" {
		flow = t.match(msg)
	}
	appendFlow(level, source, msg, flow)
}

var singleLine = strings.NewReplacer("\n", " ", "\r", " ")

func appendFlow(level, source, msg string, flow *socketFlow) {
	// Only the bridge can populate the owner field before the source tag.
	// Do not let embedded newlines create additional event headers.
	line := debugLine{
		header: time.Now().UTC().Format("15:04:05.000Z") + " " + level + " ",
		text:   "[" + source + "] " + singleLine.Replace(strings.TrimSpace(msg)),
		flow:   flow,
	}
	if line.size() > session.limit {
		session.dropped++
		return
	}
	for session.bytes+line.size() > session.limit {
		session.bytes -= session.lines[0].size()
		session.lines[0] = debugLine{}
		session.lines = session.lines[1:]
		session.dropped++
	}
	session.lines = append(session.lines, line)
	session.bytes += line.size()
}

func recordDebug(level, source, msg string) {
	session.Lock()
	defer session.Unlock()
	if capturing.Load() {
		appendDebug(level, source, msg)
	}
}

func stopDebug(keep bool) {
	if !capturing.Swap(false) {
		return
	}
	if t := owners.Swap(nil); t != nil {
		close(t.done)
	}
	session.deadline.Stop()
	session.deadline = nil
	if logrus.GetLevel() == logrus.TraceLevel {
		logrus.SetLevel(session.previous)
	}
	if keep {
		appendDebug("info", "Pixiu", "capture stopped")
		// Keep one immutable report, not the per-event allocations, socket
		// owners and linked flow index for the rest of the process lifetime.
		session.stopped = formatReport(session.lines, session.bytes, session.dropped)
	}
	session.lines, session.bytes, session.dropped = nil, 0, 0
	ReclaimMobileMemory()
}

// DebugCommand controls a process-local session. Never change the subscription,
// create an archive on disk, or send the report to a remote service.
func DebugCommand(action string) (string, error) { return debugCommand(action, nil) }

// StartDebugWithOwner enables Android VPN socket attribution for this session only.
func StartDebugWithOwner(lookup OwnerLookup) (string, error) { return debugCommand("start", lookup) }

func debugCommand(action string, lookup OwnerLookup) (string, error) {
	if action == "start" {
		attachDebug.Do(func() { logrus.AddHook(debugHook{}) })
	}
	session.Lock()
	switch action {
	case "start":
		stopDebug(false)
		session.stopped = ""
		session.previous = logrus.GetLevel()
		logrus.SetLevel(logrus.TraceLevel)
		session.limit = debugLimit
		if lookup != nil || runtime.GOOS == "android" {
			session.limit = androidDebugLimit
			owners.Store(newOwners(lookup))
		}
		capturing.Store(true)
		appendDebug("info", "Pixiu", "capture started · Mihomo debug + NetBird trace")
		var timer *time.Timer
		timer = time.AfterFunc(15*time.Minute, func() {
			session.Lock()
			if session.deadline == timer {
				stopDebug(true)
			}
			session.Unlock()
		})
		session.deadline = timer
	case "stop":
		stopDebug(true)
	case "clear":
		stopDebug(false)
		ReclaimMobileMemory()
		session.stopped = ""
	case "read":
	default:
		session.Unlock()
		return "", errors.New("invalid debug action")
	}
	state := "off"
	if capturing.Load() {
		state = "active"
	} else if session.stopped != "" {
		state = "stopped"
	}
	dropped := session.dropped
	size := session.bytes
	lines := append([]debugLine(nil), session.lines...)
	output := session.stopped
	session.Unlock()
	if state == "active" {
		output = formatReport(lines, size, dropped)
	}
	buf, err := json.Marshal(map[string]string{"debug": state, "output": output})
	return string(buf), err
}

func formatReport(lines []debugLine, size, dropped int) string {
	var bufLines strings.Builder
	bufLines.Grow(size + 96)
	if dropped > 0 {
		fmt.Fprintf(&bufLines, "warning [Pixiu] buffer full, %d older events omitted\n", dropped)
	}
	for i, line := range lines {
		if i > 0 {
			bufLines.WriteByte('\n')
		}
		bufLines.WriteString(line.header)
		if line.flow != nil {
			if label := line.flow.label.Load(); label != nil {
				bufLines.WriteString("[应用 ")
				bufLines.WriteString(*label)
				bufLines.WriteString("] ")
			}
		}
		bufLines.WriteString(line.text)
		if line.flow != nil {
			bufLines.WriteString(" · #")
			bufLines.WriteString(strconv.FormatUint(line.flow.id, 10))
		}
	}
	return bufLines.String()
}

// AndroidEvent supplements the packet trace with changes outside the VPN.
// A late callback cannot restart a stopped session.
func AndroidEvent(warning bool, message string) {
	if !capturing.Load() {
		return
	}
	level := "info"
	if warning {
		level = "warning"
	}
	recordDebug(level, "Android", message)
}
