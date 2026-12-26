package bridge

import (
	"os"
	"runtime"
	"runtime/debug"
	"runtime/metrics"
	"sync"
	"time"
)

func init() {
	// Leave explicit runtime settings and NetBird's stricter iOS policy alone.
	// Scale with the actual live heap (which includes user-supplied rule sets)
	// instead of imposing a fixed ceiling that could cause continuous GC.
	if runtime.GOOS == "android" && os.Getenv("GOGC") == "" {
		debug.SetGCPercent(50)
	}
}

var reclaim struct {
	sync.Mutex
	pending bool
	last    time.Time
}

// ReclaimMobileMemory schedules one asynchronous trim after a burst of work.
// Never run a GC from the packet loop, a UI callback or a polling timer.
func ReclaimMobileMemory() {
	if runtime.GOOS != "android" && runtime.GOOS != "ios" {
		return
	}
	reclaim.Lock()
	defer reclaim.Unlock()
	if reclaim.pending {
		return
	}
	reclaim.pending = true
	delay := max(2*time.Second, 20*time.Second-time.Since(reclaim.last))
	time.AfterFunc(delay, func() {
		// Free spans plus heap objects allocated since the last marked live
		// heap are an estimate. Skip small changes when traffic is quiet.
		s := []metrics.Sample{
			{Name: "/memory/classes/heap/free:bytes"},
			{Name: "/memory/classes/heap/objects:bytes"},
			{Name: "/gc/heap/live:bytes"},
		}
		metrics.Read(s)
		if s[0].Value.Uint64()+s[1].Value.Uint64() >= s[2].Value.Uint64()+(4<<20) {
			debug.FreeOSMemory()
		}
		reclaim.Lock()
		reclaim.last = time.Now()
		reclaim.pending = false
		reclaim.Unlock()
	})
}
