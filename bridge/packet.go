package bridge

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net/netip"
	"os"
	"sync"

	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/listener/sing"
	"github.com/metacubex/mihomo/listener/sing_tun"
	mlog "github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/sing-tun"
)

// Addresses Clash Meta for Android gives its VpnService tun.
// 172.19.0.1/30 is the gateway. 172.19.0.2 is the next address, used as the DNS portal.
const (
	cmfaGateway4 = "172.19.0.1/30"
	cmfaMTU      = 9000
)

// packetStack is the mobile userspace stack, fed with packets NetBird
// diverted out of its own tun. Mihomo does not own that tun fd.
type packetStack struct {
	mu    sync.Mutex
	pipe  *tunPipe
	stack tun.Stack
	// The return writer outlives the pipe when a profile is replaced.
	back io.Writer
}

func (p *packetStack) setReturn(w io.Writer) {
	p.mu.Lock()
	defer p.mu.Unlock()
	p.back = w
	if p.pipe == nil {
		p.pipe = newTunPipe()
	}
	p.pipe.setOut(w)
}

func (p *packetStack) start() error {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.stack != nil {
		return nil
	}
	if p.pipe != nil {
		p.pipe.Close()
	}
	p.pipe = newTunPipe()
	p.pipe.setOut(p.back)
	handler, err := newCMFAHandler()
	if err != nil {
		return err
	}
	gateway := cmfaGateway()
	// mips terminates TCP in this process. The system stack instead rewrites the
	// SYN onto 172.19.0.1 and expects the kernel to hand it to a local socket.
	// That socket never accepts on Android, so the exit is never dialed.
	stack, err := tun.NewStack("mips", tun.StackOptions{
		Context: context.Background(),
		Tun:     p.pipe,
		TunOptions: tun.Options{
			Name:         "Meta",
			MTU:          cmfaMTU,
			Inet4Address: []netip.Prefix{gateway},
		},
		UDPTimeout: sing.UDPTimeout,
		Handler:    handler,
		Logger:     stackLogger{},
	})
	if err != nil {
		return err
	}
	if err := stack.Start(); err != nil {
		_ = stack.Close()
		return err
	}
	p.stack = stack
	mlog.Infoln("pixiu packet stack up %s", gateway.String())
	return nil
}

func (p *packetStack) stop() {
	p.mu.Lock()
	stack := p.stack
	pipe := p.pipe
	p.stack = nil
	p.pipe = nil
	p.mu.Unlock()
	if pipe != nil {
		pipe.Close()
	}
	if stack != nil {
		_ = stack.Close()
		mlog.Infoln("pixiu packet stack stopped")
	}
}

func (p *packetStack) inject(packet []byte) error {
	p.mu.Lock()
	pipe := p.pipe
	running := p.stack != nil
	p.mu.Unlock()
	if !running || pipe == nil {
		return errStackDown
	}
	return pipe.inject(packet)
}

func newCMFAHandler() (*sing_tun.ListenerHandler, error) {
	base, err := sing.NewListenerHandler(sing.ListenerConfig{
		Tunnel: tunnel.Tunnel,
		Type:   C.TUN,
	})
	if err != nil {
		return nil, err
	}
	gateway := cmfaGateway()
	return &sing_tun.ListenerHandler{
		ListenerHandler: base,
		DnsAddrPorts:    dnsPortals(gateway),
		Inet4Address:    []netip.Prefix{gateway},
	}, nil
}

// dnsPortals is the address Android writes DNS to. That is DNSAddress, the
// next address after 172.19.0.1/30. The test prefix binds 127.0.0.1/30 so the
// stack can listen, and its next address is loopback, which the system stack
// drops before hijack. The phone still sends queries to DNSAddress, so that
// portal stays on the list.
func dnsPortals(gateway netip.Prefix) []netip.AddrPort {
	portal := netip.MustParseAddr(DNSAddress)
	ports := []netip.AddrPort{netip.AddrPortFrom(portal, 53)}
	next := gateway.Addr().Next()
	if next.IsValid() && next != portal {
		ports = append(ports, netip.AddrPortFrom(next, 53))
	}
	return ports
}

// cmfaGateway is 172.19.0.1/30, matching Clash Meta for Android.
// Tests set PIXIU_CMFA_TEST_PREFIX=1 so the stack can bind 127.0.0.1/30.
func cmfaGateway() netip.Prefix {
	if os.Getenv("PIXIU_CMFA_TEST_PREFIX") == "1" {
		return netip.MustParsePrefix("127.0.0.1/30")
	}
	return netip.MustParsePrefix(cmfaGateway4)
}

// tunPipe is the tun.Tun the system stack reads and writes.
// inject delivers a packet NetBird diverted. Write sends a packet back to that tun.
type tunPipe struct {
	mu     sync.Mutex
	out    io.Writer
	in     chan []byte
	closed bool
}

func newTunPipe() *tunPipe {
	return &tunPipe{in: make(chan []byte, 256)}
}

func (t *tunPipe) setOut(w io.Writer) {
	t.mu.Lock()
	t.out = w
	t.mu.Unlock()
}

func (t *tunPipe) writer() io.Writer {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.out
}

// A queued packet must outlive the caller's TUN buffer. Pool the common
// sizes, including small TCP ACKs, but never retain jumbo frames.
var smallFrames = sync.Pool{New: func() any { return new([128]byte) }}
var dataFrames = sync.Pool{New: func() any { return new([1536]byte) }}

func cloneFrame(src []byte) []byte {
	var buf []byte
	switch {
	case len(src) <= 128:
		buf = smallFrames.Get().(*[128]byte)[:len(src)]
	case len(src) <= 1536:
		buf = dataFrames.Get().(*[1536]byte)[:len(src)]
	default:
		buf = make([]byte, len(src))
	}
	copy(buf, src)
	return buf
}

// Only release slices returned by cloneFrame, after the last reader is done.
func releaseFrame(buf []byte) {
	switch cap(buf) {
	case 128:
		smallFrames.Put((*[128]byte)(buf[:128]))
	case 1536:
		dataFrames.Put((*[1536]byte)(buf[:1536]))
	}
}

func (t *tunPipe) inject(packet []byte) error {
	cloned := cloneFrame(packet)
	// The host sends checksum 0. mips drops those packets, so fill them in
	// before the stack reads.
	fixOutboundChecksums(cloned)
	t.mu.Lock()
	defer t.mu.Unlock()
	if !t.closed {
		select {
		case t.in <- cloned:
			return nil // Read now owns this buffer.
		default:
		}
	}
	releaseFrame(cloned)
	return errStackDown
}

func (t *tunPipe) Read(p []byte) (int, error) {
	pkt, ok := <-t.in
	if !ok {
		return 0, io.EOF
	}
	defer releaseFrame(pkt)
	need := tun.PacketOffset + len(pkt)
	if len(p) < need {
		return 0, io.ErrShortBuffer
	}
	copy(p[tun.PacketOffset:], pkt)
	return need, nil
}

func (t *tunPipe) Write(p []byte) (int, error) {
	pkt := p
	if tun.PacketOffset > 0 && len(p) >= tun.PacketOffset {
		pkt = p[tun.PacketOffset:]
	}
	w := t.writer()
	if w == nil {
		if tracker := owners.Load(); tracker != nil {
			tracker.packet(pkt, true, "丢包 · VPN 回写通道未连接")
		}
		return len(p), nil
	}
	cloned := cloneFrame(pkt)
	defer releaseFrame(cloned)
	// Android's tun presents checksum 0. The system stack updates that field
	// incrementally while it rewrites the flow onto the local forwarder, which
	// leaves a checksum the kernel drops. Recompute from the header so the
	// forwarded SYN actually reaches the listener.
	fixOutboundChecksums(cloned)
	n, err := w.Write(cloned[:len(cloned):len(cloned)])
	if err == nil && n != len(cloned) {
		err = io.ErrShortWrite
	}
	if tracker := owners.Load(); tracker != nil {
		reason := ""
		if err != nil {
			reason = "VPN 回写失败 · " + err.Error()
		}
		tracker.packet(pkt, true, reason)
	}
	if err != nil {
		return 0, err
	}
	return len(p), nil
}

func (t *tunPipe) Close() error {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.closed {
		return nil
	}
	t.closed = true
	close(t.in)
	return nil
}

// stackLogger forwards the system stack into the Mihomo log.
// Outside a debug session, keep one line per distinct message,
// with ports collapsed, so a NAT failure shows up without a line per packet.
type stackLogger struct{}

func (stackLogger) Trace(args ...any) {
	stackNote("pixiu stack trace", args...)
}
func (stackLogger) Debug(args ...any) {
	if capturing.Load() {
		recordDebug("debug", "Pixiu", "stack "+fmt.Sprint(args...))
	}
}
func (stackLogger) Info(args ...any) {
	stackNote("pixiu stack", args...)
}
func (stackLogger) Warn(args ...any) {
	stackNote("pixiu stack warn", args...)
}
func (stackLogger) Error(args ...any) {
	stackNote("pixiu stack error", args...)
}
func (stackLogger) Fatal(args ...any) {
	mlog.Infoln("pixiu stack fatal %s", fmt.Sprint(args...))
}
func (stackLogger) Panic(args ...any) {
	mlog.Infoln("pixiu stack panic %s", fmt.Sprint(args...))
}

// stackNote keeps one line per distinct stack message. Ports and sequence
// numbers change on every packet; collapsing digits stops a NAT failure from
// filling the ring with the same sentence.
func stackNote(prefix string, args ...any) {
	line := prefix + " " + fmt.Sprint(args...)
	noteOnce("stack:"+traceKey(line), line)
}

func traceKey(s string) string {
	b := make([]byte, 0, len(s))
	digit := false
	for i := 0; i < len(s); i++ {
		c := s[i]
		if c >= '0' && c <= '9' {
			if !digit {
				b = append(b, '#')
				digit = true
			}
			continue
		}
		digit = false
		b = append(b, c)
	}
	if len(b) > 180 {
		b = b[:180]
	}
	return string(b)
}

func noteDivert(packet []byte) {
	if t := owners.Load(); t != nil {
		t.observe(packet)
	}
	dst, ok := packetDestination(packet)
	if !ok {
		noteOnce("divert-bad", "pixiu divert unreadable packet")
		return
	}
	// Check the native address and protocol before formatting either.
	proto := packetProtocol(packet)
	newAddr, newProto := firstDivert(dst, proto)
	if newAddr {
		mlog.Infoln("pixiu divert %s", dst.String())
	}
	if newProto {
		mlog.Infoln("pixiu divert %s", proto)
	}
}

func packetProtocol(packet []byte) string {
	if len(packet) < 1 {
		return ""
	}
	switch packet[0] >> 4 {
	case 4:
		if len(packet) < 20 {
			return ""
		}
		switch packet[9] {
		case 6:
			return "tcp"
		case 17:
			return "udp"
		default:
			return ""
		}
	case 6:
		if len(packet) < 40 {
			return ""
		}
		switch packet[6] {
		case 6:
			return "tcp6"
		case 17:
			return "udp6"
		default:
			return ""
		}
	default:
		return ""
	}
}

func packetDestination(packet []byte) (netip.Addr, bool) {
	if len(packet) < 1 {
		return netip.Addr{}, false
	}
	switch packet[0] >> 4 {
	case 4:
		if len(packet) < 20 {
			return netip.Addr{}, false
		}
		return netip.AddrFrom4([4]byte{packet[16], packet[17], packet[18], packet[19]}), true
	case 6:
		if len(packet) < 40 {
			return netip.Addr{}, false
		}
		var dst [16]byte
		copy(dst[:], packet[24:40])
		return netip.AddrFrom16(dst), true
	default:
		return netip.Addr{}, false
	}
}

var errStackDown = errors.New("mihomo stack is not running")

// fixOutboundChecksums fills in the IPv4 header checksum and the TCP or UDP
// checksum. Packets that already had a correct checksum stay correct.
func fixOutboundChecksums(pkt []byte) {
	if len(pkt) < 20 || pkt[0]>>4 != 4 {
		return
	}
	ihl := int(pkt[0]&0x0f) * 4
	if ihl < 20 || len(pkt) < ihl {
		return
	}
	total := int(binary.BigEndian.Uint16(pkt[2:4]))
	if total < ihl || total > len(pkt) {
		total = len(pkt)
	}
	pkt[10], pkt[11] = 0, 0
	binary.BigEndian.PutUint16(pkt[10:12], inetChecksum(pkt[:ihl]))

	// MF also marks the first fragment. The transport checksum covers the
	// complete datagram and cannot be recomputed from a partial payload.
	frag := binary.BigEndian.Uint16(pkt[6:8]) & 0x3fff
	if frag != 0 {
		return
	}
	seg := pkt[ihl:total]
	proto := pkt[9]
	var csumAt int
	switch proto {
	case 6:
		if len(seg) < 20 {
			return
		}
		csumAt = 16
	case 17:
		if len(seg) < 8 {
			return
		}
		csumAt = 6
	default:
		return
	}
	seg[csumAt], seg[csumAt+1] = 0, 0
	sum := uint32(proto) + uint32(len(seg))
	sum += wordSum(pkt[12:20])
	sum += wordSum(seg)
	checksum := foldChecksum(sum)
	if proto == 17 && checksum == 0 {
		checksum = 0xffff
	}
	binary.BigEndian.PutUint16(seg[csumAt:], checksum)
}

func inetChecksum(b []byte) uint16 {
	return foldChecksum(wordSum(b))
}

func wordSum(b []byte) uint32 {
	var sum uint32
	for i := 0; i+1 < len(b); i += 2 {
		sum += uint32(binary.BigEndian.Uint16(b[i:]))
	}
	if len(b)%2 == 1 {
		sum += uint32(b[len(b)-1]) << 8
	}
	return sum
}

func foldChecksum(sum uint32) uint16 {
	for sum > 0xffff {
		sum = (sum & 0xffff) + (sum >> 16)
	}
	return ^uint16(sum)
}
