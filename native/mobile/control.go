// Included only in the disposable gomobile build. No extra TCP controller.
package android

import (
	"encoding/json"
	"errors"

	"github.com/metacubex/mihomo/adapter/outboundgroup"
	"github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
	"github.com/metacubex/mihomo/tunnel/statistic"
	"gopkg.in/yaml.v3"
)

// PixiuControl runs inside the VPN process on both platforms.
func PixiuControl(op, arg string) (string, error) {
	switch op {
	case "connections":
		buf, err := json.Marshal(statistic.DefaultManager.Snapshot())
		return string(buf), err
	case "close":
		if conn := statistic.DefaultManager.Get(arg); conn != nil {
			return "", conn.Close()
		}
		return "", errors.New("connection ended")
	case "settings":
		var opts struct{ Mode, Level, Node, Profile string }
		if err := json.Unmarshal([]byte(arg), &opts); err != nil {
			return "", err
		}
		// The Android VPN can reconnect without a Rust view. Restore mode and
		// logging from the same saved profile, including pre-upgrade profiles.
		if opts.Profile != "" {
			config := struct {
				Mode  string `yaml:"mode"`
				Level string `yaml:"log-level"`
			}{Mode: "rule", Level: "info"}
			if err := yaml.Unmarshal([]byte(opts.Profile), &config); err != nil {
				return "", err
			}
			opts.Mode, opts.Level = config.Mode, config.Level
		}
		mode, validMode := tunnel.ModeMapping[opts.Mode]
		level, validLevel := log.LogLevelMapping[opts.Level]
		if !validMode || !validLevel {
			return "", errors.New("invalid mode or level")
		}
		if mode == tunnel.Global {
			proxy := tunnel.Proxies()["GLOBAL"]
			if proxy == nil || opts.Node == "" {
				return "", errors.New("select an exit first")
			}
			group, ok := proxy.Adapter().(outboundgroup.SelectAble)
			if !ok {
				return "", errors.New("no global selector")
			}
			if err := group.Set(opts.Node); err != nil {
				return "", err
			}
		}
		log.SetLevel(level)
		tunnel.SetMode(mode)
		return "ok", nil
	}
	return "", errors.New("unknown control")
}
