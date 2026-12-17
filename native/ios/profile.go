//go:build ios

package NetBirdSDK

import "github.com/netbirdio/netbird/client/pixiu"

// PixiuApplyProfile accepts the same in-memory profile as Android.
func (c *Client) PixiuApplyProfile(yaml string) (string, error) {
	return pixiu.ApplyProfile([]byte(yaml))
}
