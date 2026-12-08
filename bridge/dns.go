package bridge

import (
	"net/netip"
	"sort"
	"strings"

	"github.com/metacubex/mihomo/component/trie"
	"gopkg.in/yaml.v3"
)

// DNSAddress is the VPN resolver while Mihomo owns the default route.
// It is not an overlay address, so the query enters the TUN and the packet
// stack answers it. 172.19.0.2 sits outside 100.64.0.0/10 and the fake-ip range.
const DNSAddress = "172.19.0.2"

// OverlayDNS is the NetBird resolver and the suffixes it should answer.
type OverlayDNS struct {
	Resolver string
	Suffixes []string
}

func ensureDNS(root *yaml.Node, dns OverlayDNS) {
	block := mappingGet(root, "dns")
	if block == nil || block.Kind != yaml.MappingNode {
		block = &yaml.Node{Kind: yaml.MappingNode}
		mappingSet(root, "dns", block)
	}
	setBool(block, "enable", true)
	if mode := mappingGet(block, "enhanced-mode"); mode != nil && strings.EqualFold(mode.Value, "normal") {
		mappingSet(block, "enhanced-mode", &yaml.Node{Kind: yaml.ScalarNode, Value: "redir-host"})
	}
	// Mihomo rejects dns.enable without a nameserver. A subscription that has
	// no dns block still has to load.
	ns := mappingGet(block, "nameserver")
	if ns == nil || ns.Kind != yaml.SequenceNode || len(ns.Content) == 0 {
		mappingSet(block, "nameserver", &yaml.Node{
			Kind: yaml.SequenceNode,
			Content: []*yaml.Node{
				{Kind: yaml.ScalarNode, Value: "1.1.1.1"},
			},
		})
	}

	addr, err := netip.ParseAddr(strings.TrimSpace(dns.Resolver))
	if err != nil || !addr.IsValid() || len(dns.Suffixes) == 0 {
		return
	}
	policy := mappingGet(block, "nameserver-policy")
	if policy != nil && policy.Kind != yaml.MappingNode {
		return
	}
	if policy == nil {
		policy = &yaml.Node{Kind: yaml.MappingNode}
		mappingSet(block, "nameserver-policy", policy)
	}
	server := addr.Unmap().String()
	for _, suffix := range dns.Suffixes {
		key := &yaml.Node{Kind: yaml.ScalarNode, Value: "+." + suffix, Style: yaml.SingleQuotedStyle}
		value := &yaml.Node{Kind: yaml.ScalarNode, Value: server}
		replaced := false
		for i := 0; i+1 < len(policy.Content); i += 2 {
			if policy.Content[i].Value == key.Value {
				policy.Content[i].Style = yaml.SingleQuotedStyle
				policy.Content[i+1] = value
				replaced = true
				break
			}
		}
		if !replaced {
			policy.Content = append(policy.Content, key, value)
		}
	}
}

func normalizeSuffixes(in []string) []string {
	seen := map[string]struct{}{}
	var out []string
	for _, suffix := range in {
		suffix = strings.ToLower(strings.Trim(strings.TrimSpace(suffix), "."))
		suffix = strings.TrimPrefix(suffix, "+.")
		suffix = strings.TrimPrefix(suffix, "*.")
		if _, err := trie.ValidAndSplitDomain("+." + suffix); err != nil {
			continue
		}
		if _, ok := seen[suffix]; ok {
			continue
		}
		seen[suffix] = struct{}{}
		out = append(out, suffix)
	}
	sort.Strings(out)
	return out
}

func setBool(mapping *yaml.Node, key string, value bool) {
	text := "false"
	if value {
		text = "true"
	}
	mappingSet(mapping, key, &yaml.Node{Kind: yaml.ScalarNode, Tag: "!!bool", Value: text})
}
