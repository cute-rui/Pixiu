//go:build darwin

package bridge

import (
	"fmt"
	"net"
	"syscall"
)

func bindFD(network, iface string, fd int) error {
	index, err := ifNameToIndex(iface)
	if err != nil {
		return fmt.Errorf("interface %s: %w", iface, err)
	}
	// IP_BOUND_IF on an AF_INET6 socket returns EINVAL. The v6 option is the same bind.
	level, opt := syscall.IPPROTO_IP, syscall.IP_BOUND_IF
	switch network {
	case "tcp6", "udp6", "ip6":
		level, opt = syscall.IPPROTO_IPV6, syscall.IPV6_BOUND_IF
	}
	if err := syscall.SetsockoptInt(fd, level, opt, index); err != nil {
		return fmt.Errorf("IP_BOUND_IF %s: %w", iface, err)
	}
	return nil
}

func ifNameToIndex(name string) (int, error) {
	// InterfaceByName returns the if_nametoindex value without a cgo libc call.
	iface, err := net.InterfaceByName(name)
	if err != nil {
		return 0, err
	}
	return iface.Index, nil
}
