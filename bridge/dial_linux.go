//go:build linux

package bridge

import (
	"fmt"
	"syscall"
)

func bindFD(_, iface string, fd int) error {
	if err := syscall.BindToDevice(fd, iface); err != nil {
		return fmt.Errorf("SO_BINDTODEVICE %s: %w", iface, err)
	}
	return nil
}
