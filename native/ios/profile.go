//go:build ios

package NetBirdSDK

import "github.com/netbirdio/netbird/client/pixiu"

// PixiuApplyProfile accepts the same in-memory profile as Android.
func (c *Client) PixiuApplyProfile(request string) (string, error) {
	profile, settings, err := prepareExit(request)
	if err != nil {
		return "", err
	}
	if _, err = pixiu.ApplyProfile([]byte(profile)); err != nil {
		return "", err
	}
	// Restore mode and device rules before the host installs the default
	// route. Keep the group list inside the extension during this step.
	return PixiuControl("settings", settings)
}

// PixiuNativeControl routes the shared operations through the existing client.
func (c *Client) PixiuNativeControl(op, arg string) (string, error) {
	return PixiuControl(op, arg)
}
