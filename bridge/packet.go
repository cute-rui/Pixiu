package bridge

import (
	"context"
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
// The system stack rewrites a flow onto that pair and writes it back to the tun,
// so the host TCP stack delivers it to the local forwarder.
const (
	cmfaGateway4 = "172.19.0.1/30"
	cmfaMTU      = 9000
)

// packetStack is the Mihomo Android system stack, fed with packets NetBird
// diverted out of its own tun. Mihomo does not own that tun fd.
type packetStack struct {
	mu    sync.Mutex
	pipe  *tunPipe
	stack tun.Stack
	// back is where generated packets re-enter the tun. It has to outlive the
	// pipe: Apply and Restack close the pipe, and Android restacks after every
	// select. A writer stored only on the pipe is gone, so the DNS answer is
	// built and then discarded.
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
	stack, err := tun.NewStack("system", tun.StackOptions{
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
	mlog.Infoln("pixiu system stack up %s", gateway.String())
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

func (t *tunPipe) inject(packet []byte) error {
	cloned := append([]byte(nil), packet...)
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.closed {
		return errStackDown
	}
	select {
	case t.in <- cloned:
		return nil
	default:
		return errStackDown
	}
}

func (t *tunPipe) Read(p []byte) (int, error) {
	pkt, ok := <-t.in
	if !ok {
		return 0, io.EOF
	}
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
	cloned := append([]byte(nil), pkt...)
	t.mu.Lock()
	w := t.out
	t.mu.Unlock()
	if w == nil {
		return len(p), nil
	}
	_, err := w.Write(cloned)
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
// Debug stays quiet. The other levels are kept once per distinct message,
// with ports collapsed, so a NAT failure shows up without a line per packet.
type stackLogger struct{}

func (stackLogger) Trace(args ...any) {
	stackNote("pixiu stack trace", args...)
}
func (stackLogger) Debug(args ...any) {}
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
	dst, ok := packetDestination(packet)
	if !ok {
		noteOnce("divert-bad", "pixiu divert unreadable packet")
		return
	}
	noteOnce("divert:"+dst.String(), "pixiu divert "+dst.String())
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
