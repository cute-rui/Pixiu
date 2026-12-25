package bridge

import (
	"container/list"
	"encoding/binary"
	"fmt"
	"net/netip"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unicode/utf8"
)

// Android looks up the original socket, before fake-IP and destination
// rewriting. Only endpoint metadata crosses the host boundary.
type OwnerLookup func(protocol int, local string, localPort int, remote string, remotePort int) string

var owners atomic.Pointer[ownerTracker]

type socketKey struct {
	protocol      byte
	local, remote netip.AddrPort
}

type socketFlow struct {
	socketKey
	id            uint64
	started, last time.Time
	sequence      uint32
	syn           bool
	seen          [2]byte
	bytes         [2]uint64
	target, route string
	recent        *list.Element
	label         atomic.Pointer[string]
}

type ownerTracker struct {
	sync.Mutex
	flows map[socketKey]*socketFlow
	lru   list.List
	next  uint64
	queue chan *socketFlow
	done  chan struct{}
}

func newOwners(lookup OwnerLookup) *ownerTracker {
	t := &ownerTracker{flows: make(map[socketKey]*socketFlow), done: make(chan struct{})}
	if lookup != nil {
		t.queue = make(chan *socketFlow, 256)
		go t.resolve(lookup)
	}
	return t
}

// Read transport headers only, without retaining packets. Non-initial
// fragments have no socket information.
func socketHeader(p []byte, reverse bool) (socketKey, []byte) {
	var key socketKey
	if len(p) < 20 {
		return key, nil
	}
	var src, dst netip.Addr
	var proto byte
	var offset int
	switch p[0] >> 4 {
	case 4:
		offset = int(p[0]&15) * 4
		if offset < 20 || binary.BigEndian.Uint16(p[6:8])&0x1fff != 0 {
			return key, nil
		}
		proto = p[9]
		src = netip.AddrFrom4([4]byte(p[12:16]))
		dst = netip.AddrFrom4([4]byte(p[16:20]))
	case 6:
		if len(p) < 40 {
			return key, nil
		}
		proto, offset = p[6], 40
		src = netip.AddrFrom16([16]byte(p[8:24]))
		dst = netip.AddrFrom16([16]byte(p[24:40]))
		for proto == 0 || proto == 43 || proto == 44 || proto == 60 {
			if len(p) < offset+8 {
				return key, nil
			}
			size := (int(p[offset+1]) + 1) * 8
			if proto == 44 {
				if binary.BigEndian.Uint16(p[offset+2:])&0xfff8 != 0 {
					return key, nil
				}
				size = 8
			}
			proto, offset = p[offset], offset+size
		}
	default:
		return key, nil
	}
	if !((proto == 6 && len(p) >= offset+20) || (proto == 17 && len(p) >= offset+8)) {
		return key, nil
	}
	key = socketKey{proto, netip.AddrPortFrom(src, binary.BigEndian.Uint16(p[offset:])), netip.AddrPortFrom(dst, binary.BigEndian.Uint16(p[offset+2:]))}
	if reverse {
		key.local, key.remote = key.remote, key.local
	}
	return key, p[offset:]
}

func (t *ownerTracker) observe(p []byte) { t.packet(p, false, "") }

// The two directions describe the app-facing TCP leg. A reset sent back
// by the userspace stack does not identify who closed the upstream socket.
func (t *ownerTracker) packet(p []byte, reverse bool, failure string) {
	key, segment := socketHeader(p, reverse)
	if segment == nil {
		if failure != "" {
			t.event(nil, "warning", failure)
		}
		return
	}
	direction, idx := "应用→隧道", 0
	if reverse {
		direction, idx = "隧道→应用", 1
	}
	var flags byte
	var seq uint32
	proto := "UDP"
	if key.protocol == 6 {
		flags, seq = segment[13], binary.BigEndian.Uint32(segment[4:])
		proto = "TCP"
	}
	syn := !reverse && flags&0x12 == 2
	now := time.Now()
	t.Lock()
	f := t.flows[key]
	fresh := f == nil || (syn && (!f.syn || seq != f.sequence)) ||
		(key.protocol == 17 && now.Sub(f.last) > 30*time.Second)
	if fresh {
		if f != nil {
			t.lru.Remove(f.recent)
		} else if len(t.flows) >= 2048 {
			delete(t.flows, t.lru.Remove(t.lru.Back()).(socketKey))
		}
		t.next++
		f = &socketFlow{socketKey: key, id: t.next, started: now, sequence: seq, syn: syn, recent: t.lru.PushFront(key)}
		t.flows[key] = f
		// Never wait for a Binder call on the packet path.
		select {
		case t.queue <- f:
		default:
		}
	} else {
		t.lru.MoveToFront(f.recent)
	}
	f.last = now
	first := f.bytes[idx] == 0
	if failure == "" {
		f.bytes[idx] += uint64(len(p))
	}
	level, reason := "debug", ""
	switch {
	case failure != "":
		level, reason = "warning", failure
	case flags&4 != 0 && f.seen[idx]&4 == 0:
		level, reason = "warning", "RST"
	case flags&1 != 0 && f.seen[idx]&1 == 0:
		level, reason = "info", "FIN"
	case syn && !fresh:
		reason = "SYN 重传"
	case syn:
		reason = "SYN"
	case flags&0x12 == 0x12 && first:
		reason = "SYN-ACK"
	case first:
		reason = "首次观测"
	}
	f.seen[idx] |= flags
	if reason == "" {
		t.Unlock()
		return
	}
	target, route, counts := f.target, f.route, f.bytes
	t.Unlock()
	if target != "" {
		target = " · " + target
	}
	if route != "" {
		route = " · " + route
	}
	t.event(f, level, fmt.Sprintf("[%s] %s --> %s%s%s · %s %s · %dms ↑%dB ↓%dB",
		proto, key.local, key.remote, target, route, direction, reason, now.Sub(f.started).Milliseconds(), counts[0], counts[1]))
}

func (t *ownerTracker) event(f *socketFlow, level, msg string) {
	session.Lock()
	defer session.Unlock()
	if owners.Load() == t {
		appendFlow(level, "Pixiu", msg, f)
	}
}

func (t *ownerTracker) resolve(lookup OwnerLookup) {
	for {
		select {
		case <-t.done:
			return
		case f := <-t.queue:
			if owners.Load() != t || time.Since(f.started) > 2*time.Second {
				continue
			}
			name := lookup(int(f.protocol), f.local.Addr().String(), int(f.local.Port()), f.remote.Addr().String(), int(f.remote.Port()))
			name = strings.Join(strings.Fields(name), " ")
			name = strings.NewReplacer("[", "(", "]", ")").Replace(name)
			if name == "" {
				continue
			}
			if len(name) > 160 {
				name = name[:160]
				for !utf8.ValidString(name) {
					name = name[:len(name)-1]
				}
			}
			session.Lock()
			if owners.Load() == t {
				f.label.Store(&name)
			}
			session.Unlock()
		}
	}
}

// A domain may replace the original fake IP in Mihomo events. Multiple
// sockets can use the same source port, so never guess between candidates.
func (t *ownerTracker) match(msg string) *socketFlow {
	var proto byte
	switch {
	case strings.HasPrefix(msg, "[TCP] "), strings.HasPrefix(msg, "[Metadata PreHandle] failed to sniff a domain for connection "):
		proto = 6
	case strings.HasPrefix(msg, "[UDP] "):
		proto = 17
	default:
		return nil
	}
	before, rest, ok := strings.Cut(msg, " --> ")
	if !ok {
		return nil
	}
	src, err := netip.ParseAddrPort(before[strings.LastIndexByte(before, ' ')+1:])
	if err != nil {
		return nil
	}
	target, _, _ := strings.Cut(rest, " ")
	target = strings.TrimSuffix(target, ",")
	i := strings.LastIndexByte(target, ':')
	if i <= 0 {
		return nil
	}
	port, err := strconv.ParseUint(target[i+1:], 10, 16)
	if err != nil {
		return nil
	}
	t.Lock()
	defer t.Unlock()
	var f *socketFlow
	if addr, err := netip.ParseAddrPort(target); err == nil {
		f = t.flows[socketKey{proto, src, addr}]
	} else {
		for k, candidate := range t.flows {
			if k.protocol != proto || k.local != src || k.remote.Port() != uint16(port) || time.Since(candidate.last) > 30*time.Second {
				continue
			}
			if f != nil {
				return nil
			}
			f = candidate
		}
		if f != nil && len(target) <= 300 {
			f.target = strings.Clone(target)
		}
	}
	if f == nil || time.Since(f.last) > 30*time.Second {
		return nil
	}
	if _, route, ok := strings.Cut(rest, " using "); ok && len(route) <= 128 {
		f.route = strings.Clone(route)
	}
	return f
}
