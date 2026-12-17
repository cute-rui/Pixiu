//go:build ios

package NetBirdSDK

import "github.com/netbirdio/netbird/client/pixiu"

// PixiuApplyProfile accepts the same in-memory profile as Android.
func (c *Client) PixiuApplyProfile(yaml string) (string, error) {
	return pixiu.ApplyProfile([]byte(yaml))
}

// PixiuNativeControl routes the shared operations through the existing client.
func (c *Client) PixiuNativeControl(op, arg string) (string, error) {
	return PixiuControl(op, arg)
}
