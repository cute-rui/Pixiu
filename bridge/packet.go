package bridge

import (
	"context"
	"errors"
	"io"
	"net/netip"
	"os"
	"sync"

	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/listener/sing"
	"github.com/metacubex/mihomo/listener/sing_tun"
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
}

func (p *packetStack) setReturn(w io.Writer) {
	p.mu.Lock()
	defer p.mu.Unlock()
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
	var out io.Writer
	if p.pipe != nil {
		out = p.pipe.writer()
		p.pipe.Close()
	}
	p.pipe = newTunPipe()
	p.pipe.setOut(out)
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
		Logger:     discardLogger{},
	})
	if err != nil {
		return err
	}
	if err := stack.Start(); err != nil {
		_ = stack.Close()
		return err
	}
	p.stack = stack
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
		DnsAddrPorts: []netip.AddrPort{
			netip.AddrPortFrom(gateway.Addr().Next(), 53),
		},
		Inet4Address: []netip.Prefix{gateway},
	}, nil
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

// discardLogger keeps the system stack from requiring a logging backend in tests.
type discardLogger struct{}

func (discardLogger) Trace(...any) {}
func (discardLogger) Debug(...any) {}
func (discardLogger) Info(...any)  {}
func (discardLogger) Warn(...any)  {}
func (discardLogger) Error(...any) {}
func (discardLogger) Fatal(...any) {}
func (discardLogger) Panic(...any) {}

var errStackDown = errors.New("mihomo stack is not running")
