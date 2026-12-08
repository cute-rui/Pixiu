//go:build !linux && !darwin

package bridge

import "fmt"

func bindFD(_, iface string, _ int) error {
	return fmt.Errorf("bind %s: not supported", iface)
}
