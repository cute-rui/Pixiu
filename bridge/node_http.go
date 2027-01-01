package bridge

import (
	"context"
	"errors"
	"net"
	"net/http"
	"time"

	"github.com/metacubex/mihomo/adapter"
	C "github.com/metacubex/mihomo/constant"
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
	first, cancel := context.WithTimeout(ctx, 4*time.Second)
	ms, err := measureNode(first, client, "https://www.gstatic.com/generate_204")
	cancel()
	if err == nil || ctx.Err() != nil {
		return ms, err
	}
	return measureNode(ctx, client, "https://cp.cloudflare.com/generate_204")
}

func measureNode(ctx context.Context, client *http.Client, target string) (int64, error) {
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if err != nil {
		return 0, err
	}
	start := time.Now()
	resp, err := client.Do(req)
	if err != nil {
		return 0, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusNoContent {
		return 0, errors.New("unexpected test response")
	}
	return max(1, time.Since(start).Milliseconds()), nil
}
