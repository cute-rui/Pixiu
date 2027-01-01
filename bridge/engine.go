package bridge

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/netip"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	"github.com/metacubex/mihomo/config"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/mihomo/tunnel/statistic"
)

// Engine runs one in-process Mihomo and hot-reloads a single subscription.
type Engine struct {
	mu         sync.Mutex
	protect    ProtectFunc
	profileDNS []string
	runtime    *Runtime
	selected   string
	group      string
	running    bool
	iface      string
	endpoints  []string
	stay       []netip.Prefix
	resolver   string
	suffixes   []string
	mergedKey  string
	applied    [sha256.Size]byte
	source     [sha256.Size]byte
	notice     string
	packets    packetStack
}

// SetProtectFunc installs the platform hook used while fetching a subscription
// whose URL is outside the overlay, and for DIRECT dials once a node is selected.
func (e *Engine) SetProtectFunc(fn ProtectFunc) {
	e.mu.Lock()
	e.protect = fn
	e.mu.Unlock()
}

// Protect is the hook installed by SetProtectFunc.
func (e *Engine) Protect() ProtectFunc {
	e.mu.Lock()
	defer e.mu.Unlock()
	return e.protect
}

// SetStay records non-default NetBird networks. Dials to those addresses stay
// inside the tunnel. A selected node picks the list up immediately.
func (e *Engine) SetStay(prefixes []netip.Prefix) {
	e.mu.Lock()
	e.stay = append([]netip.Prefix(nil), prefixes...)
	selected := e.selected
	protect := e.protect
	stay := e.stayLocked()
	e.mu.Unlock()
	if selected == "" {
		return
	}
	installDialHook(stay, protect, physicalInterface())
}

// SetOverlayDNS records the NetBird resolver and the suffixes it answers.
// It does not reload Mihomo. A reload suspends the tunnel and drops the
// connections the selected node is carrying.
func (e *Engine) SetOverlayDNS(resolver string, suffixes []string) error {
	resolver = strings.TrimSpace(resolver)
	suffixes = normalizeSuffixes(suffixes)
	e.mu.Lock()
	e.resolver = resolver
	e.suffixes = suffixes
	e.mu.Unlock()
	return nil
}

func (e *Engine) stayLocked() []netip.Prefix {
	if len(e.stay) == 0 {
		return nil
	}
	return append([]netip.Prefix(nil), e.stay...)
}

// SetUnderlay records the NetBird interface and peer public endpoints used to
// keep mesh control traffic out of the selected proxy. It does not restart
// the tunnel.
func (e *Engine) SetUnderlay(iface string, endpoints []string) {
	e.mu.Lock()
	e.iface = iface
	e.endpoints = append([]string(nil), endpoints...)
	e.mu.Unlock()
}

// SetProfileDNS remembers resolvers that are not the tunnel DNS. The next
// subscription fetch uses them so the lookup does not follow Mihomo.
func (e *Engine) SetProfileDNS(servers []string) {
	e.mu.Lock()
	e.profileDNS = usableDNS(servers)
	e.mu.Unlock()
}

// SetReturnWriter receives IP packets Mihomo writes back toward the host.
func (e *Engine) SetReturnWriter(w io.Writer) {
	e.packets.setReturn(w)
}

// WritePacket delivers one diverted IP packet to Mihomo.
func (e *Engine) WritePacket(packet []byte) error {
	e.mu.Lock()
	selected := e.selected
	e.mu.Unlock()
	if selected == "" {
		noteOnce("divert-idle", "pixiu divert dropped: exit node is not selected")
		return errors.New("mihomo exit node is not selected")
	}
	noteDivert(packet)
	err := e.packets.inject(packet)
	if err != nil {
		if tracker := owners.Load(); tracker != nil {
			tracker.packet(packet, false, "丢包 · 转发队列已满或协议栈停止")
		}
		noteOnce("inject:"+err.Error(), "pixiu inject "+err.Error())
	}
	return err
}

// The Android SDK can start a legacy SRV sync as soon as the VPN service
// is created. Once the host owns a saved profile, only its explicit imports
// should replace it. Manual discovery and ApplySubscription stay available.
var hostOwnsProfile atomic.Bool

func UseSavedProfile() { hostOwnsProfile.Store(true) }

var errSavedProfile = errors.New("Pixiu is using a locally saved profile")

// UpdateSubscription fetches one subscription and hot-reloads Mihomo.
// The previously selected node is kept when it is still present.
func (e *Engine) UpdateSubscription(ctx context.Context, rawURL string) (string, error) {
	if hostOwnsProfile.Load() {
		return "", errSavedProfile
	}
	e.mu.Lock()
	protect := e.protect
	prev := e.selected
	dnsServers := usableDNS(e.profileDNS)
	e.mu.Unlock()

	body, err := fetchSubscription(ctx, rawURL, protect, nil, dnsServers)
	if err != nil {
		return "", err
	}
	if hostOwnsProfile.Load() {
		return "", errSavedProfile
	}
	return e.ApplySubscription(body, prev)
}

// ApplySubscription hot-reloads Mihomo from subscription bytes already in memory.
// NetBird is not restarted. A selected node that disappeared is cleared and
// recorded in TakeNotice.
func (e *Engine) ApplySubscription(body []byte, previous string) (string, error) {
	if err := PrepareHome(""); err != nil {
		return "", err
	}
	// A reconnect must still restore selection and the forwarding stack.
	// Only reuse the parsed configuration if the underlay also matches.
	source := sha256.Sum256(body)
	e.mu.Lock()
	reuse := e.running && e.source == source && e.mergedKey == e.underlayKeyLocked()
	e.mu.Unlock()
	if !reuse {
		defer ReclaimMobileMemory()
		rt, err := ParseSubscription(body)
		if err != nil {
			return "", err
		}
		if err := e.apply(rt, source); err != nil {
			return "", err
		}
	}

	if previous != "" && !e.hasNode(previous) {
		e.stopExit("gone:" + previous)
		return e.nodesJSON(), nil
	}
	if previous != "" {
		if err := e.Select(previous); err != nil {
			e.stopExit("unusable:" + previous + "\n" + err.Error())
			return e.nodesJSON(), nil
		}
	}
	return e.nodesJSON(), nil
}

func (e *Engine) apply(rt *Runtime, source [sha256.Size]byte) error {
	merged, key, err := e.merged(rt.YAML)
	if err != nil {
		return err
	}
	sum := sha256.Sum256(merged)
	e.mu.Lock()
	if e.running && e.applied == sum {
		e.source, e.mergedKey = source, key
		e.mu.Unlock()
		return nil
	}
	e.mu.Unlock()
	raw, err := config.UnmarshalRawConfig(merged)
	if err != nil {
		return fmt.Errorf("invalid subscription: %w", err)
	}
	if runtime.GOOS == "android" || runtime.GOOS == "ios" {
		if err := e.prepareGeo(raw, merged); err != nil {
			return err
		}
	}
	cfg, err := config.ParseRawConfig(raw)
	if err != nil {
		return fmt.Errorf("invalid subscription: %w", err)
	}
	if err := applyConfig(cfg, rt.Group); err != nil {
		return err
	}

	e.mu.Lock()
	// Selection needs only the node index. Do not pin the YAML (including
	// credentials and rule data) for the life of the tunnel.
	e.runtime = &Runtime{Group: rt.Group, Nodes: rt.Nodes}
	e.source = source
	e.group = rt.Group
	e.running = true
	e.selected = ""
	e.mergedKey = key
	e.applied = sum
	e.mu.Unlock()
	e.packets.stop()
	return nil
}

// Select switches the active proxy inside the already loaded subscription group.
// It does not reload Mihomo or restart NetBird. With no protect hook and no
// physical interface, it returns an error and leaves the selection empty.
func (e *Engine) Select(name string) error {
	e.mu.Lock()
	rt := e.runtime
	group := e.group
	protect := e.protect
	already := e.selected == name
	e.mu.Unlock()
	if rt == nil {
		return errors.New("subscription is not loaded")
	}
	var node *Node
	for i := range rt.Nodes {
		if rt.Nodes[i].Name == name {
			node = &rt.Nodes[i]
			break
		}
	}
	if node == nil {
		return fmt.Errorf("unknown node %s", name)
	}
	if strings.TrimSpace(node.Server) == "" {
		return fmt.Errorf("refusing %s: proxy server is empty", name)
	}
	if already {
		return nil
	}
	iface := physicalInterface()
	if protect == nil && iface == "" {
		return errors.New("no egress for the mihomo exit")
	}

	proxy, ok := tunnel.Proxies()[group]
	if !ok {
		return fmt.Errorf("group %s is not loaded", group)
	}
	selector, ok := proxy.Adapter().(outboundgroup.SelectAble)
	if !ok {
		return fmt.Errorf("group %s is not a select group", group)
	}
	if err := selector.Set(name); err != nil {
		return err
	}
	// Clash Meta closes the group's live flows so the next packet uses the
	// node that was just selected.
	closeGroupConnections(group)
	if err := e.packets.start(); err != nil {
		return err
	}
	e.mu.Lock()
	stay := e.stayLocked()
	e.mu.Unlock()
	installDialHook(stay, protect, iface)
	e.mu.Lock()
	e.selected = name
	e.notice = ""
	e.mu.Unlock()
	return nil
}

// Restack ensures forwarding after a platform TUN renewal. MIPS owns its
// TCP state in userspace and never binds the platform fd. SetReturnWriter
// already switches the return path. Closing a live stack here loses flows.
func (e *Engine) Restack() error {
	e.mu.Lock()
	name := e.selected
	e.mu.Unlock()
	if name == "" {
		return nil
	}
	return e.packets.start()
}

// SelectedNode is empty until a node is chosen.
func (e *Engine) SelectedNode() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	return e.selected
}

// TakeNotice returns and clears the reason the Mihomo exit was stopped, if any.
func (e *Engine) TakeNotice() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	n := e.notice
	e.notice = ""
	return n
}

// Logs is the recent Mihomo core log, including dial failures for the selected node.
func (e *Engine) Logs() string {
	return Logs()
}

// ExcludedRoutes is one public-endpoint CIDR per line. Overlay addresses are absent.
func (e *Engine) ExcludedRoutes() string {
	e.mu.Lock()
	endpoints := append([]string(nil), e.endpoints...)
	e.mu.Unlock()
	return strings.Join(ExcludedCIDRs(endpoints), "\n")
}

// Clear stops using Mihomo as the exit. It does not select a NetBird exit node.
func (e *Engine) Clear() {
	clearDialHook()
	e.packets.stop()
	e.mu.Lock()
	e.selected = ""
	e.mu.Unlock()
	ReclaimMobileMemory()
}

// Stop shuts Mihomo down.
func (e *Engine) Stop() {
	e.Clear()
	if e.running {
		shutdownConfig()
	}
	e.mu.Lock()
	e.running = false
	e.runtime = nil
	e.mu.Unlock()
}

func closeGroupConnections(group string) {
	if group == "" || statistic.DefaultManager == nil {
		return
	}
	statistic.DefaultManager.Range(func(c statistic.Tracker) bool {
		for _, name := range c.Chains() {
			if name == group {
				_ = c.Close()
				break
			}
		}
		return true
	})
}

func (e *Engine) stopExit(notice string) {
	e.mu.Lock()
	e.notice = notice
	e.mu.Unlock()
	e.Clear()
}

func (e *Engine) merged(yaml []byte) ([]byte, string, error) {
	e.mu.Lock()
	iface := e.iface
	endpoints := append([]string(nil), e.endpoints...)
	dns := OverlayDNS{Resolver: e.resolver, Suffixes: append([]string(nil), e.suffixes...)}
	key := e.underlayKeyLocked()
	e.mu.Unlock()
	out, err := MergeRuntime(yaml, iface, endpoints, dns)
	if err != nil {
		return nil, "", err
	}
	return out, key, nil
}

func (e *Engine) underlayKeyLocked() string {
	return e.iface + "\n" + strings.Join(e.endpoints, "\n") + "\n" + e.resolver + "\n" + strings.Join(e.suffixes, ",")
}

func (e *Engine) hasNode(name string) bool {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.runtime == nil {
		return false
	}
	for _, n := range e.runtime.Nodes {
		if n.Name == name {
			return true
		}
	}
	return false
}

func (e *Engine) nodesJSON() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.runtime == nil {
		return "[]"
	}
	buf, err := json.Marshal(e.runtime.Nodes)
	if err != nil {
		return "[]"
	}
	return string(buf)
}
