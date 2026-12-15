//go:build android

package android

import (
	"context"

	"github.com/netbirdio/netbird/client/pixiu"
)

// Protector excludes a socket from the VPN. Android passes VpnService.protect.
type Protector interface {
	Protect(fd int) bool
}

// SetPixiuProtector installs the VPN protect hook used for subscription fetches
// that are not addressed to the overlay.
func (c *Client) SetPixiuProtector(p Protector) {
	if p == nil {
		pixiu.SetProtectFunc(nil)
		return
	}
	pixiu.SetProtectFunc(p.Protect)
}

// SetPixiuHome is the app files directory Mihomo uses for Country.mmdb.
func (c *Client) SetPixiuHome(dir string) error {
	return pixiu.SetHome(dir)
}

// PixiuUpdateSubscription fetches the single Mihomo subscription and returns
// a JSON node list. Mihomo hot-reloads; NetBird is not restarted.
func (c *Client) PixiuUpdateSubscription(url string) (string, error) {
	c.pushPixiuUnderlay()
	return pixiu.UpdateSubscription(context.Background(), url)
}

// PixiuApplyProfile hot-reloads Mihomo from profile YAML already on the device.
func (c *Client) PixiuApplyProfile(yaml string) (string, error) {
	c.pushPixiuUnderlay()
	return pixiu.ApplyProfile([]byte(yaml))
}

// PixiuDiscoverSubscription looks up _pixiu._tcp.<management host>.
// dnsServers is one non-tunnel resolver address per line. The JSON result
// describes the profile URL; it does not write the subscription slot.
func (c *Client) PixiuDiscoverSubscription(managementURL, dnsServers string) (string, error) {
	return pixiu.DiscoverSubscription(context.Background(), managementURL, dnsServers)
}

// PixiuSetRoutes records the selected TUN prefixes. Default routes are ignored.
func (c *Client) PixiuSetRoutes(routes string) {
	pixiu.SetStayPrefixes(routes)
}

// PixiuSetOverlayDNS points overlay suffixes at the NetBird resolver.
func (c *Client) PixiuSetOverlayDNS(resolver, suffixes string) error {
	return pixiu.SetOverlayDNS(resolver, suffixes)
}

// PixiuDNS is the VPN DNS address Mihomo answers while it owns the default route.
func (c *Client) PixiuDNS() string {
	return pixiu.DNSAddress()
}

// PixiuSelectNode switches the Mihomo exit to name.
// The NetBird engine keeps running; only the Mihomo outbound changes.
func (c *Client) PixiuSelectNode(name string) error {
	c.pushPixiuUnderlay()
	return pixiu.SelectNode(name)
}

// PixiuClearNode disables the Mihomo exit without selecting a NetBird exit node.
func (c *Client) PixiuClearNode() {
	pixiu.ClearNode()
}

// PixiuRestack reopens the Mihomo system stack after Android rebuilds the tun.
func (c *Client) PixiuRestack() error {
	return pixiu.Restack()
}

// PixiuExitNotice is why the last reload stopped the Mihomo exit, or empty.
// The value is cleared by the call.
func (c *Client) PixiuExitNotice() string {
	return pixiu.ExitNotice()
}

// PixiuLogs is the Mihomo core log while that exit is loaded, one event per line.
func (c *Client) PixiuLogs() string {
	return pixiu.Logs()
}

// PixiuSupportLog is the Clash core log and the recent NetBird log.
func (c *Client) PixiuSupportLog() string {
	return pixiu.SupportLog()
}

// PixiuExcludedRoutes is one public peer endpoint CIDR per line.
// Overlay addresses are not included.
func (c *Client) PixiuExcludedRoutes() string {
	return pixiu.ExcludedRoutes()
}

func (c *Client) pushPixiuUnderlay() {
	pixiu.SetUnderlay(c.pixiuInterface(), c.pixiuEndpoints())
}

func (c *Client) pixiuInterface() string {
	cc := c.getConnectClient()
	if cc == nil {
		return ""
	}
	engine := cc.Engine()
	if engine == nil {
		return ""
	}
	return engine.WgInterfaceName()
}

func (c *Client) pixiuEndpoints() []string {
	if c.recorder == nil {
		return nil
	}
	full := c.recorder.GetFullStatus()
	out := make([]string, 0, len(full.Peers)*3+len(full.Relays))
	for _, peer := range full.Peers {
		out = append(out,
			peer.LocalIceCandidateEndpoint,
			peer.RemoteIceCandidateEndpoint,
			peer.RelayServerAddress,
		)
	}
	for _, relay := range full.Relays {
		out = append(out, relay.URI)
	}
	return out
}
