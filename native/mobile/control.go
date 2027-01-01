// Included only in the disposable gomobile build. No extra TCP controller.
package android

import (
	"context"
	"crypto/tls"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/url"
	"strings"
	"time"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	"github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/mihomo/tunnel/statistic"
	bridge "github.com/pixiu/mihomo-bridge"
	"gopkg.in/yaml.v3"
)

// SocketOwner is supplied only by Android 10+ while the user is recording.
type SocketOwner interface {
	Lookup(protocol int, local string, localPort int, remote string, remotePort int) string
}

func PixiuStartDebug(owner SocketOwner) (string, error) {
	if owner == nil {
		return bridge.DebugCommand("start")
	}
	return bridge.StartDebugWithOwner(owner.Lookup)
}

// Android excludes resolver sockets from its VPN. iOS uses its system resolvers.
type DiscoveryProtector interface{ Protect(fd int) bool }

// PixiuUseSavedProfile must precede the Android SDK's automatic startup sync.
func PixiuUseSavedProfile() { bridge.UseSavedProfile() }

// PixiuDiscover is read-only, including when no tunnel or engine is running.
func PixiuDiscover(managementURL, servers string, protector DiscoveryProtector) string {
	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	var protect bridge.ProtectFunc
	if protector != nil {
		protect = protector.Protect
	}
	result, _ := bridge.DiscoverJSON(ctx, managementURL, strings.Fields(servers), protect)
	return result
}

type exitSettings struct {
	Mode, Level, Node, LocalRules string
	IPv4Only                      bool
}

// Only modify the in-memory copy. The next selection starts from the original
// subscription, even after a process restart. The node's server being an IPv4
// literal alone says nothing about its ability to reach IPv6 destinations.
func prepareExit(arg string) (string, string, error) {
	var request struct{ Profile, Node, LocalRules string }
	if err := json.Unmarshal([]byte(arg), &request); err != nil {
		return "", "", err
	}
	var doc map[string]any
	if err := yaml.Unmarshal([]byte(request.Profile), &doc); err != nil {
		return "", "", err
	}
	if request.LocalRules == "" {
		request.LocalRules = "[]"
	}
	opts := exitSettings{LocalRules: request.LocalRules, Mode: "rule", Level: "info", Node: request.Node, IPv4Only: doc["ipv6"] == false}
	if mode, ok := doc["mode"].(string); ok {
		opts.Mode = mode
	}
	if level, ok := doc["log-level"].(string); ok {
		opts.Level = level
	}
	nodes, _ := doc["proxies"].([]any)
	for _, item := range nodes {
		node, _ := item.(map[string]any)
		if node["name"] == opts.Node && node["ip-version"] == "ipv4" {
			opts.IPv4Only = true
		}
	}
	if opts.IPv4Only {
		// Normalize bare feeds first: their generated select group and MATCH
		// rule must exist before prepending the IPv6 guard.
		if _, _, err := bridge.NormalizeSubscription(doc); err != nil {
			return "", "", err
		}
		doc["ipv6"] = false
		dns, _ := doc["dns"].(map[string]any)
		if dns == nil {
			dns = make(map[string]any)
		}
		dns["ipv6"] = false
		doc["dns"] = dns
		// AAAA suppression cannot cover cached or literal addresses. Reject
		// these before GeoIP or a DIRECT dial. NetBird traffic has already
		// been separated by the tunnel filter. Keep the IPv6 VPN route.
		rules, _ := doc["rules"].([]any)
		switch opts.Mode {
		case "direct":
			rules = []any{"MATCH,DIRECT"}
		case "global":
			rules = []any{"MATCH,GLOBAL"}
		}
		doc["rules"] = append([]any{"IP-CIDR6,::/0,REJECT,no-resolve"}, rules...)
		body, err := yaml.Marshal(doc)
		if err != nil {
			return "", "", err
		}
		request.Profile = string(body)
	}
	settings, err := json.Marshal(opts)
	return request.Profile, string(settings), err
}

// PixiuControl runs inside the VPN process on both platforms.
func PixiuControl(op, arg string) (string, error) {
	switch op {
	case "test-node":
		var node map[string]any
		if err := yaml.Unmarshal([]byte(arg), &node); err != nil {
			return "", errors.New("invalid proxy")
		}
		ctx, cancel := context.WithTimeout(context.Background(), 16*time.Second)
		defer cancel()
		ms, err := bridge.TestNode(ctx, node)
		if err != nil {
			var network net.Error
			var cert *tls.CertificateVerificationError
			var request *url.Error
			var dns *net.DNSError
			switch {
			case errors.Is(err, bridge.ErrNodeTLSTimeout):
				return `{"timeout":"tls"}`, nil
			case errors.Is(err, bridge.ErrNodeResponseTimeout):
				return `{"timeout":"response"}`, nil
			case errors.Is(err, bridge.ErrNodeConnectTimeout):
				return `{"timeout":"connect"}`, nil
			case ctx.Err() != nil || errors.Is(err, context.DeadlineExceeded) || errors.As(err, &network) && network.Timeout():
				return `{"timeout":"unknown"}`, nil
			case errors.As(err, &cert):
				return `{"failed":"tls"}`, nil
			case errors.As(err, &dns):
				return `{"failed":"dns"}`, nil
			case errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF):
				return `{"failed":"closed"}`, nil
			case errors.As(err, &request):
				return `{"failed":"network"}`, nil
			default:
				return `{"failed":"response"}`, nil
			}
		}
		buf, err := json.Marshal(map[string]int64{"delay": ms})
		return string(buf), err
	case "debug":
		return bridge.DebugCommand(arg)
	case "prepare":
		profile, settings, err := prepareExit(arg)
		if err != nil {
			return "", err
		}
		buf, err := json.Marshal(map[string]string{"profile": profile, "settings": settings})
		return string(buf), err
	case "traffic":
		manager := statistic.DefaultManager
		var totals struct {
			Up    int64 `json:"uploadTotal"`
			Down  int64 `json:"downloadTotal"`
			Count int   `json:"count"`
		}
		totals.Up, totals.Down = manager.Total()
		manager.Range(func(statistic.Tracker) bool { totals.Count++; return true })
		buf, err := json.Marshal(totals)
		return string(buf), err
	case "connections":
		buf, err := json.Marshal(connectionList())
		return string(buf), err
	case "close":
		if conn := statistic.DefaultManager.Get(arg); conn != nil {
			return "", conn.Close()
		}
		return "", errors.New("connection ended")
	case "local-rules":
		if err := bridge.UpdateLocalRules(arg, ""); err != nil {
			return "", err
		}
		return "ok", nil
	case "settings":
		var opts exitSettings
		if err := json.Unmarshal([]byte(arg), &opts); err != nil {
			return "", err
		}
		mode, validMode := tunnel.ModeMapping[opts.Mode]
		level, validLevel := log.LogLevelMapping[opts.Level]
		if !validMode || !validLevel {
			return "", errors.New("invalid mode or level")
		}
		if mode == tunnel.Global {
			proxy := tunnel.Proxies()["GLOBAL"]
			if proxy == nil || opts.Node == "" {
				return "", errors.New("select an exit first")
			}
			group, ok := proxy.Adapter().(outboundgroup.SelectAble)
			if !ok {
				return "", errors.New("no global selector")
			}
			if err := group.Set(opts.Node); err != nil {
				return "", err
			}
		}
		// Global and direct normally bypass rules. In IPv4-only mode
		// prepareExit supplies the corresponding catch-all after the guard.
		if opts.IPv4Only {
			mode = tunnel.Rule
		}
		if opts.LocalRules != "" {
			if err := bridge.UpdateLocalRules(opts.LocalRules, opts.Mode); err != nil {
				return "", err
			}
		}
		bridge.SetLogLevel(level)
		tunnel.SetMode(mode)
		return "ok", nil
	}
	return "", errors.New("unknown control")
}

// PixiuDebugEvent receives the Android host's network and VPN lifecycle.
func PixiuDebugEvent(warning bool, message string) {
	bridge.AndroidEvent(warning, message)
}

// PixiuTrimMemory is non-blocking even when called from Android's main thread.
func PixiuTrimMemory() { bridge.ReclaimMobileMemory() }

// Send only the fields used for displaying, searching and closing a connection.
// Do not marshal the engine's internal metadata or drop rows beyond the first
// screen: the user can search all connections.
type mobileConnection struct {
	ID       string   `json:"id"`
	Upload   int64    `json:"upload"`
	Download int64    `json:"download"`
	Rule     string   `json:"rule"`
	Chains   []string `json:"chains"`
	Metadata struct {
		Host        string `json:"host,omitempty"`
		Destination string `json:"destinationIP,omitempty"`
		Port        uint16 `json:"destinationPort,string"`
		Source      string `json:"sourceIP,omitempty"`
		SourcePort  uint16 `json:"sourcePort,string,omitempty"`
		Process     string `json:"process,omitempty"`
		ProcessPath string `json:"processPath,omitempty"`
		Network     string `json:"network,omitempty"`
	} `json:"metadata"`
}

type mobileConnections struct {
	Up          int64              `json:"uploadTotal"`
	Down        int64              `json:"downloadTotal"`
	Connections []mobileConnection `json:"connections"`
}

func connectionList() mobileConnections {
	m := statistic.DefaultManager
	var result mobileConnections
	result.Up, result.Down = m.Total()
	m.Range(func(c statistic.Tracker) bool {
		info := c.Info()
		row := mobileConnection{ID: c.ID(), Upload: info.UploadTotal.Load(), Download: info.DownloadTotal.Load(), Rule: info.Rule, Chains: info.Chain}
		if meta := info.Metadata; meta != nil {
			v := &row.Metadata
			v.Host, v.Port, v.SourcePort = meta.Host, meta.DstPort, meta.SrcPort
			if meta.DstIP.IsValid() {
				v.Destination = meta.DstIP.String()
			}
			if meta.SrcIP.IsValid() {
				v.Source = meta.SrcIP.String()
			}
			v.Process, v.ProcessPath, v.Network = meta.Process, meta.ProcessPath, meta.NetWork.String()
		}
		result.Connections = append(result.Connections, row)
		return true
	})
	return result
}
