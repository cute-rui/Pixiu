package bridge

import (
	"encoding/json"
	"errors"
	"net/netip"
	"strings"
	"sync"

	"github.com/metacubex/mihomo/config"
	C "github.com/metacubex/mihomo/constant"
	P "github.com/metacubex/mihomo/constant/provider"
	"github.com/metacubex/mihomo/hub/executor"
	"github.com/metacubex/mihomo/rules"
	"github.com/metacubex/mihomo/tunnel"
)

// Mihomo has one process-wide rules table. Keep the subscription slice
// immutable so disabling every group restores exactly the loaded rules.
var deviceRules struct {
	sync.Mutex
	base      []C.Rule
	sub       map[string][]C.Rule
	providers map[string]P.RuleProvider
	selector  string
	groups    []domainGroup
	bypass    bool
}

type domainGroup struct {
	Domains []string `json:"domains"`
	Target  string   `json:"target"`
	Exact   bool     `json:"exact"`
	Enabled bool     `json:"enabled"`
}

func withGroups(base []C.Rule, selector string, groups []domainGroup, bypass bool) ([]C.Rule, error) {
	if bypass {
		return base, nil
	}
	var local []C.Rule
	for _, g := range groups {
		if !g.Enabled {
			continue
		}
		target := ""
		switch g.Target {
		case "direct":
			target = "DIRECT"
		case "reject":
			target = "REJECT"
		case "proxy":
			target = selector
		default:
			return nil, errors.New("invalid local rule target")
		}
		kind := "DOMAIN-SUFFIX"
		if g.Exact {
			kind = "DOMAIN"
		}
		for _, domain := range g.Domains {
			if _, err := netip.ParseAddr(domain); err == nil || !strings.Contains(domain, ".") || strings.ContainsAny(domain, ",/*:\r\n\t ") {
				return nil, errors.New("invalid local domain")
			}
			rule, err := rules.ParseRule(kind, domain, target, nil, nil)
			if err != nil {
				return nil, err
			}
			local = append(local, rule)
		}
	}
	if len(local) == 0 {
		return base, nil
	}
	// The IPv4-only guard must still precede every domain match.
	out := make([]C.Rule, 0, len(base)+len(local))
	if len(base) > 0 && base[0].RuleType() == C.IPCIDR && base[0].Payload() == "::/0" && base[0].Adapter() == "REJECT" {
		out = append(out, base[0])
		base = base[1:]
	}
	out = append(out, local...)
	return append(out, base...), nil
}

func applyConfig(cfg *config.Config, selector string) error {
	d := &deviceRules
	d.Lock()
	defer d.Unlock()
	base := cfg.Rules
	current, err := withGroups(base, selector, d.groups, d.bypass)
	if err != nil {
		return err
	}
	cfg.Rules = current
	executor.ApplyConfig(cfg, true)
	d.base, d.sub, d.providers, d.selector = base, cfg.SubRules, cfg.RuleProviders, selector
	return nil
}

func shutdownConfig() {
	d := &deviceRules
	d.Lock()
	defer d.Unlock()
	executor.Shutdown()
	d.base, d.sub, d.providers, d.selector = nil, nil, nil, ""
}

// UpdateLocalRules updates only rule matching, keeping established streams,
// providers, the selected exit and the userspace packet stack alive.
// An empty mode retains the current mode. An empty group list removes overrides.
func UpdateLocalRules(raw, mode string) error {
	var groups []domainGroup
	if err := json.Unmarshal([]byte(raw), &groups); err != nil {
		return err
	}
	d := &deviceRules
	d.Lock()
	defer d.Unlock()
	bypass := d.bypass
	if mode != "" {
		bypass = mode != "rule"
	}
	current, err := withGroups(d.base, d.selector, groups, bypass)
	if err != nil {
		return err
	}
	if d.selector != "" {
		tunnel.UpdateRules(current, d.sub, d.providers)
	}
	d.groups, d.bypass = groups, bypass
	return nil
}
