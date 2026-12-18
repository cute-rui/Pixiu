//go:build ios

package NetBirdSDK

import "github.com/netbirdio/netbird/client/pixiu"

// PixiuApplyProfile accepts the same in-memory profile as Android.
func (c *Client) PixiuApplyProfile(request string) (string, error) {
	profile, settings, err := prepareExit(request)
	if err != nil {
		return "", err
	}
	_, err = pixiu.ApplyProfile([]byte(profile))
	return settings, err
}

// PixiuNativeControl routes the shared operations through the existing client.
func (c *Client) PixiuNativeControl(op, arg string) (string, error) {
	return PixiuControl(op, arg)
}
