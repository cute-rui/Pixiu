//go:build android || ios

package pixiu

import (
	"context"
	"io"
	"net/netip"
	"strings"
	"sync"

	log "github.com/sirupsen/logrus"

	"github.com/pixiu/mihomo-bridge"

	"github.com/netbirdio/netbird/client/iface/device"
)

// Controller is the mobile Mihomo exit. NetBird keeps the system TUN.
type Controller struct {
	engine *bridge.Engine
	device *device.FilteredDevice
	extra  []netip.Prefix
}

var (
	mu         sync.Mutex
	controller = &Controller{engine: &bridge.Engine{}}
)

func current() *Controller {
	return controller
}

// AttachDevice remembers the live TUN filter so a later node selection can
// divert non-overlay packets without restarting WireGuard.
func AttachDevice(dev *device.FilteredDevice) {
	mu.Lock()
	defer mu.Unlock()
	controller.device = dev
	if dev == nil {
		controller.engine.SetReturnWriter(nil)
	} else {
		controller.engine.SetReturnWriter(tunReturn{dev: dev})
	}
	controller.applyDivertLocked()
}

// SetUnderlay records peer public endpoints so profile rules can keep them DIRECT.
func SetUnderlay(iface string, endpoints []string) {
	mu.Lock()
	defer mu.Unlock()
	controller.engine.SetUnderlay(iface, endpoints)
}

// ExitNotice reports why the Mihomo exit was stopped on the last reload, once.
func ExitNotice() string {
	mu.Lock()
	engine := controller.engine
	mu.Unlock()
	return engine.TakeNotice()
}

// Logs is the Mihomo core log for the running exit.
func Logs() string {
	mu.Lock()
	engine := controller.engine
	mu.Unlock()
	return engine.Logs()
}

// ExcludedRoutes is one public-endpoint CIDR per line.
func ExcludedRoutes() string {
	mu.Lock()
	engine := controller.engine
	mu.Unlock()
	return engine.ExcludedRoutes()
}

// SetProtectFunc excludes subscription fetches from the system TUN when the
// URL is not a NetBird address.
func SetProtectFunc(fn func(fd int) bool) {
	mu.Lock()
	defer mu.Unlock()
	if fn == nil {
		controller.engine.SetProtectFunc(nil)
		return
	}
	controller.engine.SetProtectFunc(bridge.ProtectFunc(fn))
}

// SetHome selects the directory where Mihomo stores Country.mmdb.
func SetHome(dir string) error {
	return bridge.PrepareHome(dir)
}

// UpdateSubscription loads the single subscription and hot-reloads Mihomo.
func UpdateSubscription(ctx context.Context, rawURL string) (string, error) {
	mu.Lock()
	engine := controller.engine
	mu.Unlock()
	return engine.UpdateSubscription(ctx, rawURL)
}

// ApplyProfile hot-reloads Mihomo from a rule profile already in memory.
func ApplyProfile(body []byte) (string, error) {
	mu.Lock()
	engine := controller.engine
	mu.Unlock()
	return engine.ApplySubscription(body, engine.SelectedNode())
}

// SelectNode enables one subscription node. Native default routes are not
// selected here; the platform installs them only after this returns nil.
// Restack reopens the Mihomo system stack after the platform rebuilds its tun.
func Restack() error {
	mu.Lock()
	defer mu.Unlock()
	return controller.engine.Restack()
}

func SelectNode(name string) error {
	mu.Lock()
	defer mu.Unlock()
	if err := controller.engine.Select(name); err != nil {
		return err
	}
	controller.applyDivertLocked()
	return nil
}

// ClearNode turns the Mihomo exit off. It does not reselect a NetBird exit node.
func ClearNode() {
	mu.Lock()
	defer mu.Unlock()
	controller.engine.Clear()
	controller.applyDivertLocked()
}

// SetStayPrefixes records the TUN route list. Default routes are dropped.
// While a Mihomo node is selected, the remaining prefixes stay on WireGuard.
func SetStayPrefixes(routes string) {
	prefixes := bridge.StayPrefixes(routes)
	mu.Lock()
	defer mu.Unlock()
	controller.extra = prefixes
	controller.engine.SetStay(prefixes)
	controller.applyDivertLocked()
}

// SetOverlayDNS tells Mihomo to ask the NetBird resolver for these suffixes.
// The dial stays in the tunnel because the resolver is an overlay address.
func SetOverlayDNS(resolver, suffixes string) error {
	return current().engine.SetOverlayDNS(resolver, splitList(suffixes))
}

// DNSAddress is the VPN DNS server while Mihomo owns the default route.
func DNSAddress() string {
	return bridge.DNSAddress
}

func splitList(text string) []string {
	if strings.TrimSpace(text) == "" {
		return nil
	}
	return strings.FieldsFunc(text, func(r rune) bool {
		return r == ';' || r == ',' || r == '\n' || r == ' ' || r == '\t'
	})
}

func (c *Controller) applyDivertLocked() {
	if c.device == nil {
		if c.engine.SelectedNode() != "" {
			log.Warn("pixiu divert skipped: tun filter is not attached")
		}
		return
	}
	if c.engine.SelectedNode() == "" {
		c.device.SetDivert(nil, nil)
		return
	}
	log.Infof("pixiu divert installed, stay prefixes %d", len(c.extra))
	c.device.SetDivert(packetSink{engine: c.engine}, c.extra)
}

type packetSink struct {
	engine *bridge.Engine
}

func (s packetSink) WritePacket(packet []byte) error {
	return s.engine.WritePacket(packet)
}

type tunReturn struct {
	dev *device.FilteredDevice
}

func (t tunReturn) Write(p []byte) (int, error) {
	if t.dev == nil {
		return 0, io.ErrClosedPipe
	}
	if err := t.dev.Inject(p); err != nil {
		return 0, err
	}
	return len(p), nil
}
