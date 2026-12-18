package bridge

import (
	"strconv"
	"testing"
)

func TestLogRingOrder(t *testing.T) {
	var r logRing
	for i := 0; i < 2*logCap+17; i++ {
		r.add(strconv.Itoa(i))
		if i != 0 && i != logCap-1 && i != logCap && i != 2*logCap+16 {
			continue
		}
		lines := r.snapshot()
		if len(lines) != min(logCap, i+1) {
			t.Fatalf("size %d at %d", len(lines), i)
		}
		for j, line := range lines {
			if want := strconv.Itoa(i + 1 - len(lines) + j); line != want {
				t.Fatalf("at %d entry %d = %q, want %q", i, j, line, want)
			}
		}
	}
}

func BenchmarkLogBuffer(b *testing.B) {
	const event = "12:13:14 info [TCP] connection"
	b.Run("copy", func(b *testing.B) {
		lines := make([]string, logCap)
		for b.Loop() {
			lines = append(lines, event)
			lines = append([]string(nil), lines[len(lines)-logCap:]...)
		}
	})
	b.Run("ring", func(b *testing.B) {
		var r logRing
		for range logCap {
			r.add(event)
		}
		for b.Loop() {
			r.add(event)
		}
	})
}
