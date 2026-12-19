package bridge

import (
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
	protocol   byte
	local      netip.AddrPort
	remotePort uint16
}
type socketFlow struct {
	socketKey
	remote    netip.Addr
	sequence  uint32
	started   time.Time
	ambiguous bool
	label     atomic.Pointer[string]
}
type ownerTracker struct {
	sync.Mutex
	flows map[socketKey]*socketFlow
	queue chan *socketFlow
	done  chan struct{}
}

func newOwners(lookup OwnerLookup) *ownerTracker {
	t := &ownerTracker{flows: make(map[socketKey]*socketFlow), queue: make(chan *socketFlow, 128), done: make(chan struct{})}
	go t.resolve(lookup)
	return t
}

// Never retain the packet or block the forwarding path on an Android binder
// call. Ignore non-initial fragments and unsupported extension headers.
func (t *ownerTracker) observe(p []byte) {
	if len(p) < 20 {
		return
	}
	var src, dst netip.Addr
	var protocol byte
	var offset int
	switch p[0] >> 4 {
	case 4:
		offset = int(p[0]&15) * 4
		if offset < 20 || binary.BigEndian.Uint16(p[6:8])&0x1fff != 0 {
			return
		}
		protocol = p[9]
		src = netip.AddrFrom4([4]byte(p[12:16]))
		dst = netip.AddrFrom4([4]byte(p[16:20]))
	case 6:
		if len(p) < 40 {
			return
		}
		protocol, offset = p[6], 40
		src = netip.AddrFrom16([16]byte(p[8:24]))
		dst = netip.AddrFrom16([16]byte(p[24:40]))
	default:
		return
	}
	var seq uint32
	switch protocol {
	case 6:
		if len(p) < offset+20 || p[offset+13]&0x12 != 0x02 {
			return
		}
		seq = binary.BigEndian.Uint32(p[offset+4:])
	case 17:
		if len(p) < offset+8 {
			return
		}
	default:
		return
	}
	key := socketKey{protocol, netip.AddrPortFrom(src, binary.BigEndian.Uint16(p[offset:])), binary.BigEndian.Uint16(p[offset+2:])}
	now := time.Now()
	t.Lock()
	defer t.Unlock()
	prev := t.flows[key]
	recent := prev != nil && now.Sub(prev.started) < 30*time.Second
	if recent && prev.remote == dst && prev.sequence == seq {
		return
	}
	if len(t.flows) >= 2048 {
		clear(t.flows)
	}
	f := &socketFlow{socketKey: key, remote: dst, sequence: seq, started: now, ambiguous: recent && (prev.remote != dst || prev.ambiguous)}
	t.flows[key] = f
	select {
	case t.queue <- f:
	default:
		delete(t.flows, key)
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
			name := lookup(int(f.protocol), f.local.Addr().String(), int(f.local.Port()), f.remote.String(), int(f.remotePort))
			name = strings.Join(strings.Fields(name), " ")
			if name == "" {
				continue
			}
			if len(name) > 160 {
				name = name[:160]
				for !utf8.ValidString(name) {
					name = name[:len(name)-1]
				}
			}
			proto := "TCP"
			if f.protocol == 17 {
				proto = "UDP"
			}
			session.Lock()
			if owners.Load() == t {
				f.label.Store(&name)
				appendDebug("info", "来源应用", fmt.Sprintf("%s · [%s] %s --> %s", name, proto, f.local, netip.AddrPortFrom(f.remote, f.remotePort)))
			}
			session.Unlock()
		}
	}
}

// Associate a Mihomo success or failure with its original socket. If the
// destination has become a domain, only accept an unambiguous recent flow.
func (t *ownerTracker) match(msg string) *socketFlow {
	var proto byte
	switch {
	case strings.HasPrefix(msg, "[TCP] "):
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
	i := strings.LastIndexByte(target, ':')
	if i <= 0 {
		return nil
	}
	port, err := strconv.ParseUint(target[i+1:], 10, 16)
	if err != nil {
		return nil
	}
	t.Lock()
	f := t.flows[socketKey{proto, src, uint16(port)}]
	t.Unlock()
	if f == nil || time.Since(f.started) > 30*time.Second {
		return nil
	}
	if addr, err := netip.ParseAddrPort(target); err == nil {
		if addr.Addr() != f.remote {
			return nil
		}
	} else if f.ambiguous {
		return nil
	}
	return f
}
