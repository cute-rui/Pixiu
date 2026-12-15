package main

import (
	"os"
	"strconv"

	bridge "github.com/pixiu/mihomo-bridge"
)

func main() {
	port, err := strconv.Atoi(getenv("NB_SS_PORT", "8388"))
	if err != nil {
		os.Stderr.WriteString("profile port is unusable\n")
		os.Exit(1)
	}
	raw, err := bridge.RuleProfile(os.Getenv("NB_SJC_ADDR"), port, getenv("NB_SS_CIPHER", "rc4-md5"), os.Getenv("NB_SS_PASSWORD"))
	if err != nil {
		os.Stderr.WriteString("profile is incomplete\n")
		os.Exit(1)
	}
	if ip := os.Getenv("NB_PROBE_IP"); ip != "" {
		raw = append(raw, []byte("hosts:\n  probe.pixiu.test: "+ip+"\ndns:\n  enable: true\n  enhanced-mode: redir-host\n  nameserver:\n    - 1.1.1.1\n")...)
	}
	if err := os.WriteFile(os.Getenv("NB_PROFILE_OUT"), raw, 0o600); err != nil {
		os.Stderr.WriteString("could not write profile\n")
		os.Exit(1)
	}
}

func getenv(name, fallback string) string {
	if v := os.Getenv(name); v != "" {
		return v
	}
	return fallback
}
