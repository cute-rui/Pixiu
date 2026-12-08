//go:build ios

package NetBirdSDK

import (
	"context"

	"github.com/netbirdio/netbird/client/pixiu"
	"github.com/pixiu/mihomo-bridge"
)

// PixiuUpdateSubscription fetches the single Mihomo subscription and returns
// a JSON node list. tvOS does not call this.
func (c *Client) PixiuUpdateSubscription(url string) (string, error) {
	return pixiu.UpdateSubscription(context.Background(), url)
}

// PixiuSetRoutes records selected TUN prefixes. Default routes are ignored.
func (c *Client) PixiuSetRoutes(routes string) {
	pixiu.SetStayPrefixes(routes)
}

// PixiuSetOverlayDNS points overlay suffixes at the NetBird resolver.
func (c *Client) PixiuSetOverlayDNS(resolver, suffixes string) error {
	return pixiu.SetOverlayDNS(resolver, suffixes)
}

// PixiuSelectNode switches the Mihomo exit to name.
// iface is the physical interface from the packet tunnel's current path.
func (c *Client) PixiuSelectNode(name string, iface string) error {
	bridge.SetPhysicalInterface(iface)
	return pixiu.SelectNode(name)
}

// PixiuClearNode disables the Mihomo exit without selecting a NetBird exit node.
func (c *Client) PixiuClearNode() {
	pixiu.ClearNode()
}

// PixiuRestack reopens the Mihomo system stack after iOS applies new tunnel settings.
func (c *Client) PixiuRestack() error {
	return pixiu.Restack()
}

// PixiuSupportLog is the Clash core log and the recent NetBird log.
func (c *Client) PixiuSupportLog() string {
	return pixiu.SupportLog()
}
