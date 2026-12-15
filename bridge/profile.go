package bridge

import (
	"fmt"
	"strconv"
	"strings"
)

// RuleProfile is one Mihomo rule document for a single Shadowsocks exit.
// The server is the address of that exit. Rules send every flow to it.
func RuleProfile(server string, port int, cipher, password string) ([]byte, error) {
	server = strings.TrimSpace(server)
	cipher = strings.TrimSpace(cipher)
	if server == "" || cipher == "" || password == "" || port < 1 || port > 65535 {
		return nil, fmt.Errorf("shadowsocks profile is incomplete")
	}
	var b strings.Builder
	b.WriteString("mode: rule\n")
	b.WriteString("proxies:\n")
	b.WriteString("  - name: sjc\n")
	b.WriteString("    type: ss\n")
	b.WriteString("    server: ")
	b.WriteString(yamlScalar(server))
	b.WriteString("\n    port: ")
	b.WriteString(strconv.Itoa(port))
	b.WriteString("\n    cipher: ")
	b.WriteString(yamlScalar(cipher))
	b.WriteString("\n    password: ")
	b.WriteString(yamlScalar(password))
	b.WriteString("\nproxy-groups:\n")
	b.WriteString("  - name: Proxy\n")
	b.WriteString("    type: select\n")
	b.WriteString("    proxies:\n")
	b.WriteString("      - sjc\n")
	b.WriteString("rules:\n")
	b.WriteString("  - MATCH,Proxy\n")
	return []byte(b.String()), nil
}

func yamlScalar(s string) string {
	if s == "" || strings.ContainsAny(s, ":#{}[]&*!|>'\"%@` \t\n") {
		return strconv.Quote(s)
	}
	return s
}
