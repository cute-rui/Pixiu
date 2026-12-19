package bridge

import (
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/sirupsen/logrus"
)

// Leave room for UTF-16 expansion and Pixiu's timeline in the Android
// clipboard transaction. Only allocate the extra buffer during capture.
const debugLimit = 360 * 1024

var capturing atomic.Bool
var attachDebug sync.Once

type debugLine struct {
	text string
	flow *socketFlow
}

func (line debugLine) size() int {
	if line.flow != nil {
		return len(line.text) + 172
	}
	return len(line.text)
}

var session struct {
	sync.Mutex
	lines          []debugLine
	bytes, dropped int
	deadline       *time.Timer
	previous       logrus.Level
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
	stamp := time.Now().UTC().Format("15:04:05.000Z")
	line := debugLine{text: stamp + " " + level + " [" + source + "] " + strings.TrimSpace(msg)}
	if t := owners.Load(); t != nil && source == "Mihomo" {
		line.flow = t.match(msg)
	}
	if line.size() > debugLimit {
		session.dropped++
		return
	}
	for session.bytes+line.size() > debugLimit {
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

func stopDebug() {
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
	appendDebug("info", "Pixiu", "capture stopped")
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
		stopDebug()
		session.lines, session.bytes, session.dropped = nil, 0, 0
		session.previous = logrus.GetLevel()
		logrus.SetLevel(logrus.TraceLevel)
		if lookup != nil {
			owners.Store(newOwners(lookup))
		}
		capturing.Store(true)
		appendDebug("info", "Pixiu", "capture started · Mihomo debug + NetBird trace")
		var timer *time.Timer
		timer = time.AfterFunc(15*time.Minute, func() {
			session.Lock()
			if session.deadline == timer {
				stopDebug()
			}
			session.Unlock()
		})
		session.deadline = timer
	case "stop":
		stopDebug()
	case "clear":
		stopDebug()
		session.lines, session.bytes, session.dropped = nil, 0, 0
	case "read":
	default:
		session.Unlock()
		return "", errors.New("invalid debug action")
	}
	state := "off"
	if capturing.Load() {
		state = "active"
	} else if len(session.lines) > 0 {
		state = "stopped"
	}
	dropped := session.dropped
	lines := append([]debugLine(nil), session.lines...)
	session.Unlock()
	var bufLines strings.Builder
	for i, line := range lines {
		if i > 0 {
			bufLines.WriteByte('\n')
		}
		bufLines.WriteString(line.text)
		if line.flow != nil {
			if label := line.flow.label.Load(); label != nil {
				bufLines.WriteString(" · ")
				bufLines.WriteString(*label)
			}
		}
	}
	output := bufLines.String()
	if dropped > 0 {
		output = fmt.Sprintf("warning [Pixiu] buffer full, %d older events omitted\n", dropped) + output
	}
	buf, err := json.Marshal(map[string]string{"debug": state, "output": output})
	return string(buf), err
}
