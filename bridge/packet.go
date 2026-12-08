package bridge

import (
	"context"
	"errors"
	"io"
	"net/netip"
	"sync"
	"time"

	"github.com/metacubex/mihomo/component/resolver"
	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/listener/sing"
	"github.com/metacubex/mihomo/tunnel"
	mips "github.com/metacubex/mipstack"
	"github.com/metacubex/sing/common/buf"
	M "github.com/metacubex/sing/common/metadata"
	N "github.com/metacubex/sing/common/network"
)

// packetStack turns diverted IP packets into Mihomo connections so the
// profile rules, not a second VPN, choose the outbound.
type packetStack struct {
	mu     sync.Mutex
	stack  *mips.Stack
	ret    io.Writer
	cancel context.CancelFunc
	done   chan struct{}
}

func (p *packetStack) setReturn(w io.Writer) {
	p.mu.Lock()
	p.ret = w
	p.mu.Unlock()
}

func (p *packetStack) start() error {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.stack != nil {
		return nil
	}
	st, err := mips.New(mips.Config{
		Promiscuous: true,
		MTU:         9000,
	})
	if err != nil {
		return err
	}
	// Android's VpnService TUN delivers packets with checksum offload, the
	// same way Clash Meta's system/gVisor stack reads them. Validating those
	// checksums drops every flow.
	var offload mips.RXChecksumOffload
	offload.SetIPv4Header(true).SetTCP(true).SetUDP(true).SetICMPv4(true).SetICMPv6(true)
	st.SetRXChecksumOffload(offload)
	ctx, cancel := context.WithCancel(context.Background())
	handler, err := sing.NewListenerHandler(sing.ListenerConfig{
		Tunnel: tunnel.Tunnel,
		Type:   C.TUN,
	})
	if err != nil {
		cancel()
		_ = st.Close()
		return err
	}
	if _, err := mips.NewTCPForwarder(st, mips.TCPForwarderOptions{}, func(req *mips.TCPForwarderRequest) {
		forwardTCP(ctx, handler, req)
	}); err != nil {
		cancel()
		_ = st.Close()
		return err
	}
	if _, err := mips.NewUDPForwarder(st, mips.UDPForwarderOptions{}, func(req *mips.UDPForwarderRequest) {
		forwardUDP(ctx, handler, req)
	}); err != nil {
		cancel()
		_ = st.Close()
		return err
	}
	if err := st.Start(); err != nil {
		cancel()
		_ = st.Close()
		return err
	}
	done := make(chan struct{})
	p.stack = st
	p.cancel = cancel
	p.done = done
	go p.readLoop(st, done)
	return nil
}

func (p *packetStack) stop() {
	p.mu.Lock()
	cancel := p.cancel
	st := p.stack
	done := p.done
	p.cancel = nil
	p.stack = nil
	p.done = nil
	p.mu.Unlock()
	if cancel != nil {
		cancel()
	}
	if st != nil {
		_ = st.Close()
	}
	if done != nil {
		select {
		case <-done:
		case <-time.After(2 * time.Second):
		}
	}
}

func (p *packetStack) inject(packet []byte) error {
	p.mu.Lock()
	st := p.stack
	p.mu.Unlock()
	if st == nil {
		return errStackDown
	}
	_, err := st.Write([][]byte{packet}, 0)
	return err
}

func (p *packetStack) readLoop(st *mips.Stack, done chan struct{}) {
	defer close(done)
	batch := st.BatchSize()
	if batch < 1 {
		batch = 1
	}
	buffers := make([][]byte, batch)
	sizes := make([]int, batch)
	for i := range buffers {
		buffers[i] = make([]byte, 65535)
	}
	for {
		n, err := st.Read(buffers, sizes, 0)
		p.mu.Lock()
		w := p.ret
		p.mu.Unlock()
		for i := 0; i < n; i++ {
			if w == nil || sizes[i] <= 0 {
				continue
			}
			pkt := make([]byte, sizes[i])
			copy(pkt, buffers[i][:sizes[i]])
			_, _ = w.Write(pkt)
		}
		if err != nil {
			return
		}
	}
}

func forwardTCP(ctx context.Context, handler *sing.ListenerHandler, req *mips.TCPForwarderRequest) {
	flow := req.Flow()
	conn, err := req.Accept(ctx)
	if err != nil {
		return
	}
	if flow.Destination.Port() == 53 {
		go func() {
			_ = resolver.RelayDnsConn(ctx, conn, resolver.DefaultDnsReadTimeout)
		}()
		return
	}
	meta := M.Metadata{
		Source:      M.SocksaddrFromNetIP(flow.Source),
		Destination: M.SocksaddrFromNetIP(flow.Destination),
	}
	go func() {
		if err := handler.NewConnection(ctx, conn, meta); err != nil {
			_ = conn.Close()
		}
	}()
}

func forwardUDP(ctx context.Context, handler *sing.ListenerHandler, req *mips.UDPForwarderRequest) {
	flow := req.Flow()
	payload := append([]byte(nil), req.Payload()...)
	if flow.Destination.Port() == 53 {
		responder, err := req.DetachForReplies()
		if err != nil {
			return
		}
		go replyDNS(ctx, responder, flow.Destination, payload)
		return
	}
	responder, err := req.DetachForReplies()
	if err != nil {
		return
	}
	buffer := buf.NewSize(len(payload))
	_, _ = buffer.Write(payload)
	handler.NewPacket(ctx, flow.Source, buffer, M.Metadata{
		Source:      M.SocksaddrFromNetIP(flow.Source),
		Destination: M.SocksaddrFromNetIP(flow.Destination),
	}, func(N.PacketConn) N.PacketWriter {
		return udpBack{responder: responder}
	})
}

func replyDNS(ctx context.Context, responder *mips.UDPForwarderResponder, dest netip.AddrPort, payload []byte) {
	msg, err := resolver.RelayDnsPacket(ctx, payload, make([]byte, resolver.SafeDnsPacketSize))
	if err != nil || len(msg) == 0 {
		return
	}
	_, _ = responder.ReplyFrom(msg, dest)
}

type udpBack struct {
	responder *mips.UDPForwarderResponder
}

func (w udpBack) WritePacket(buffer *buf.Buffer, destination M.Socksaddr) error {
	defer buffer.Release()
	if !destination.IsIP() {
		return errStackDown
	}
	_, err := w.responder.ReplyFrom(buffer.Bytes(), destination.AddrPort())
	return err
}

var errStackDown = errors.New("mihomo stack is not running")
