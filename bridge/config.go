package bridge

import (
	"bytes"
	"encoding/base64"
	"errors"
	"fmt"
	"strings"

	"gopkg.in/yaml.v3"
)

var (
	errNotOverlay = errors.New("proxy server is not a NetBird address")
	errNoProxies  = errors.New("subscription has no proxies")
	errInvalidSub = errors.New("invalid subscription")
)

// Node is one outbound proxy the UI can select.
type Node struct {
	Name   string `json:"name"`
	Type   string `json:"type"`
	Server string `json:"server"`
	Port   int    `json:"port"`
}

// Runtime is the Mihomo config produced from one subscription.
type Runtime struct {
	YAML  []byte
	Group string
	Nodes []Node
}

// ParseSubscription decodes one Clash/Mihomo subscription (raw YAML, or YAML
// wrapped in base64) into a runtime config.
//
// The first type:select group is the group the UI switches. Every concrete
// proxy is a member of that group, so each one can be selected as its
// outbound. When the document has no select group, proxies are placed in a
// group named Pixiu and the only rule is MATCH,Pixiu. Profile rules otherwise
// stay; mode is rule, so those rules decide what reaches the selected node.
func ParseSubscription(raw []byte) (*Runtime, error) {
	doc, err := decodeSubscription(raw)
	if err != nil {
		return nil, err
	}
	group, nodes, err := NormalizeSubscription(doc)
	if err != nil {
		return nil, err
	}
	out, err := yaml.Marshal(doc)
	if err != nil {
		return nil, err
	}
	return &Runtime{YAML: out, Group: group, Nodes: nodes}, nil
}

// Reuse the document parsed during detection. Provider and rule lists can
// dominate the memory needed for loading even a small number of proxies.
func decodeSubscription(raw []byte) (map[string]any, error) {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 {
		return nil, errInvalidSub
	}
	if doc := subscriptionDoc(trimmed); doc != nil {
		return doc, nil
	}
	compact := bytes.Map(func(r rune) rune {
		switch r {
		case ' ', '\n', '\r', '\t':
			return -1
		default:
			return r
		}
	}, trimmed)
	encoding := base64.RawStdEncoding
	if bytes.HasSuffix(compact, []byte("=")) {
		encoding = base64.StdEncoding
	}
	decoded := make([]byte, encoding.DecodedLen(len(compact)))
	n, err := encoding.Decode(decoded, compact)
	if err != nil {
		return nil, errInvalidSub
	}
	doc := subscriptionDoc(bytes.TrimSpace(decoded[:n]))
	if doc == nil {
		return nil, errInvalidSub
	}
	return doc, nil
}

func subscriptionDoc(b []byte) map[string]any {
	var doc map[string]any
	if err := yaml.Unmarshal(b, &doc); err != nil {
		return nil
	}
	_, proxies := doc["proxies"]
	_, groups := doc["proxy-groups"]
	if !proxies && !groups {
		return nil
	}
	return doc
}

// NormalizeSubscription edits the caller's decoded document in place. Mobile
// hosts can add their IP-family policy without encoding and parsing it again.
func NormalizeSubscription(doc map[string]any) (string, []Node, error) {
	proxies := mapSlice(doc["proxies"])
	concrete := concreteProxies(proxies)
	if len(concrete) == 0 {
		return "", nil, errNoProxies
	}

	groups := mapSlice(doc["proxy-groups"])

	groupName := ""
	var nodes []Node
	var group map[string]any
	for _, g := range groups {
		if !strings.EqualFold(str(g["type"]), "select") {
			continue
		}
		name := str(g["name"])
		if name == "" {
			continue
		}
		found := nodesForNames(stringList(g["proxies"]), concrete)
		if len(found) == 0 {
			continue
		}
		groupName = name
		nodes = found
		group = g
		break
	}

	if groupName == "" {
		names := make([]any, 0, len(concrete))
		nodes = make([]Node, 0, len(concrete))
		for _, p := range concrete {
			names = append(names, p.Name)
			nodes = append(nodes, p)
		}
		groups = append(groups, map[string]any{
			"name":    "Pixiu",
			"type":    "select",
			"proxies": names,
		})
		doc["proxy-groups"] = groups
		doc["rules"] = []any{"MATCH,Pixiu"}
		groupName = "Pixiu"
	} else {
		seen := make(map[string]bool, len(nodes))
		for _, n := range nodes {
			seen[n.Name] = true
		}
		names := stringList(group["proxies"])
		proxies := make([]any, 0, len(names)+len(concrete))
		for _, name := range names {
			proxies = append(proxies, name)
		}
		for _, p := range concrete {
			if seen[p.Name] {
				continue
			}
			proxies = append(proxies, p.Name)
			nodes = append(nodes, p)
		}
		group["proxies"] = proxies
	}
	if len(stringList(doc["rules"])) == 0 {
		doc["rules"] = []any{"MATCH," + groupName}
	}

	tun := asMap(doc["tun"])
	tun["enable"] = false
	tun["stack"] = "gvisor"
	tun["auto-route"] = false
	tun["auto-detect-interface"] = false
	doc["tun"] = tun
	// The phone is the TUN, not a local proxy. A subscription that opens
	// these listeners binds [::]:1080 and [::]:1053 inside the VPN process.
	for _, key := range []string{"port", "socks-port", "redir-port", "tproxy-port", "mixed-port"} {
		doc[key] = 0
	}
	doc["allow-lan"] = false
	// A subscription must not install a second dashboard in the VPN process.
	// Either a path or a name enables Mihomo's automatic UI downloader.
	for _, key := range []string{"external-ui", "external-ui-name", "external-ui-url"} {
		delete(doc, key)
	}
	if dns, ok := doc["dns"].(map[string]any); ok {
		delete(dns, "listen")
	}
	// Rule mode keeps the profile rules in charge of the selected node.
	doc["mode"] = "rule"
	doc["log-level"] = "info"

	return groupName, nodes, nil
}

func concreteProxies(items []map[string]any) []Node {
	var nodes []Node
	for _, item := range items {
		typ := strings.ToLower(str(item["type"]))
		switch typ {
		case "", "select", "url-test", "fallback", "load-balance", "relay":
			continue
		}
		name := str(item["name"])
		if name == "" {
			continue
		}
		nodes = append(nodes, Node{
			Name:   name,
			Type:   typ,
			Server: str(item["server"]),
			Port:   asInt(item["port"]),
		})
	}
	return nodes
}

func nodesForNames(names []string, concrete []Node) []Node {
	byName := make(map[string]Node, len(concrete))
	for _, n := range concrete {
		byName[n.Name] = n
	}
	var nodes []Node
	for _, name := range names {
		if n, ok := byName[name]; ok {
			nodes = append(nodes, n)
		}
	}
	return nodes
}

func mapSlice(v any) []map[string]any {
	switch s := v.(type) {
	case []any:
		out := make([]map[string]any, 0, len(s))
		for _, item := range s {
			if m, ok := item.(map[string]any); ok {
				out = append(out, m)
			}
		}
		return out
	case []map[string]any:
		return s
	default:
		return nil
	}
}

func asMap(v any) map[string]any {
	if m, ok := v.(map[string]any); ok {
		return m
	}
	return map[string]any{}
}

func stringList(v any) []string {
	switch s := v.(type) {
	case []any:
		out := make([]string, 0, len(s))
		for _, item := range s {
			if str, ok := item.(string); ok {
				out = append(out, str)
			}
		}
		return out
	case []string:
		return s
	default:
		return nil
	}
}

func str(v any) string {
	switch s := v.(type) {
	case string:
		return s
	case fmt.Stringer:
		return s.String()
	default:
		return ""
	}
}

func asInt(v any) int {
	switch n := v.(type) {
	case int:
		return n
	case int64:
		return int(n)
	case uint64:
		return int(n)
	case float64:
		return int(n)
	default:
		return 0
	}
}
