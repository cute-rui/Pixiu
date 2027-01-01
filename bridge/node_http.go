package bridge

import (
	"context"
	"crypto/tls"
	"errors"
	"net"
	"net/http"
	"net/http/httptrace"
	"sync/atomic"
	"time"

	"github.com/metacubex/mihomo/adapter"
	C "github.com/metacubex/mihomo/constant"
)

// Keep timeouts actionable without copying URLs or credentials into the UI.
var (
	ErrNodeConnectTimeout  = errors.New("proxy connection timeout")
	ErrNodeTLSTimeout      = errors.New("proxy TLS timeout")
	ErrNodeResponseTimeout = errors.New("proxy response timeout")
)

// Build a private adapter, even when a live selector exists. Loading a profile
// or changing the selector here would interrupt existing connections. Keep the
// destination hostname intact so the proxy, not the phone, resolves it.
func nodeHTTP(node map[string]any) (*http.Client, func(), error) {
	if str(node["server"]) == "" || node["type"] == "direct" || str(node["dialer-proxy"]) != "" {
		return nil, nil, errors.New("not a standalone proxy")
	}
	proxy, err := adapter.ParseProxy(node)
	if err != nil {
		return nil, nil, errors.New("invalid proxy")
	}
	transport := &http.Transport{
		DialContext: func(ctx context.Context, network, address string) (net.Conn, error) {
			metadata := &C.Metadata{NetWork: C.TCP}
			if err := metadata.SetRemoteAddress(address); err != nil {
				return nil, err
			}
			ctx, cancel := context.WithTimeout(ctx, 6*time.Second)
			defer cancel()
			return proxy.DialContext(ctx, metadata)
		},
		TLSHandshakeTimeout:   7 * time.Second,
		ResponseHeaderTimeout: 8 * time.Second,
	}
	return &http.Client{Transport: transport}, func() {
		transport.CloseIdleConnections()
		_ = proxy.Close()
	}, nil
}

// TestNode checks the HTTPS response through this node only. Never use DIRECT
// as a fallback for a measurement, even if the device itself has connectivity.
func TestNode(ctx context.Context, node map[string]any) (int64, error) {
	client, closeNode, err := nodeHTTP(node)
	if err != nil {
		return 0, err
	}
	defer closeNode()
	// A single blocked test site must not mark an otherwise usable exit
	// offline. Measure only the successful request, through the same node.
	first, cancel := context.WithTimeout(ctx, 6*time.Second)
	ms, err := measureNode(first, client, "https://www.gstatic.com/generate_204", http.StatusNoContent)
	cancel()
	if err == nil || ctx.Err() != nil {
		return ms, err
	}
	// This destination also works for IPv4-only relays without working DNS.
	// Verify the certificate for the IP and never collect the trace body.
	return measureNode(ctx, client, "https://1.1.1.1/cdn-cgi/trace", http.StatusOK)
}

func measureNode(ctx context.Context, client *http.Client, target string, status int) (int64, error) {
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	var stage atomic.Int32
	ctx = httptrace.WithClientTrace(ctx, &httptrace.ClientTrace{
		TLSHandshakeStart: func() { stage.Store(1) },
		TLSHandshakeDone: func(_ tls.ConnectionState, err error) {
			if err == nil {
				stage.Store(2)
			}
		},
	})
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if err != nil {
		return 0, err
	}
	start := time.Now()
	resp, err := client.Do(req)
	if err != nil {
		var network net.Error
		if errors.Is(err, context.DeadlineExceeded) || errors.As(err, &network) && network.Timeout() {
			switch stage.Load() {
			case 1:
				return 0, ErrNodeTLSTimeout
			case 2:
				return 0, ErrNodeResponseTimeout
			default:
				return 0, ErrNodeConnectTimeout
			}
		}
		return 0, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != status {
		return 0, errors.New("unexpected test response")
	}
	return max(1, time.Since(start).Milliseconds()), nil
}
