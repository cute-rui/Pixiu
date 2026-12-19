package bridge

import (
	"encoding/binary"
	"encoding/json"
	"net/netip"
	"strings"
	"testing"
	"time"
)

func testSocketPacket(proto byte, src, dst string, srcPort, dstPort uint16) []byte {
	a, b := netip.MustParseAddr(src), netip.MustParseAddr(dst)
	offset := 20
	if a.Is6() {
		offset = 40
	}
	p := make([]byte, offset+20)
	if a.Is6() {
		p[0], p[6] = 0x60, proto
		copy(p[8:24], a.AsSlice())
		copy(p[24:40], b.AsSlice())
	} else {
		p[0], p[9] = 0x45, proto
		copy(p[12:16], a.AsSlice())
		copy(p[16:20], b.AsSlice())
	}
	binary.BigEndian.PutUint16(p[offset:], srcPort)
	binary.BigEndian.PutUint16(p[offset+2:], dstPort)
	if proto == 6 {
		p[offset+13] = 2
	}
	return p
}

func TestDebugOwnerAttribution(t *testing.T) {
	t.Cleanup(func() { _, _ = DebugCommand("clear") })
	_, err := StartDebugWithOwner(func(proto int, src string, sp int, dst string, dp int) string {
		if proto == 6 && src == "100.64.3.17" && sp == 49226 && dst == "192.168.0.1" && dp == 7 {
			return "UID 12345 · App\nName · org.example.app"
		}
		if proto == 17 && src == "fd12::1" && sp == 52975 && dst == "2001:db8::2" && dp == 53 {
			return "UID 22345"
		}
		return ""
	})
	if err != nil {
		t.Fatal(err)
	}
	tcp := testSocketPacket(6, "100.64.3.17", "192.168.0.1", 49226, 7)
	udp := testSocketPacket(17, "fd12::1", "2001:db8::2", 52975, 53)
	for i := 0; i < 4; i++ {
		noteDivert(tcp)
		noteDivert(udp)
	}
	const warning = "[TCP] dial DIRECT (match RuleSet/lan_ip) 100.64.3.17:49226 --> 192.168.0.1:7 error: connection refused"
	recordDebug("warning", "Mihomo", warning)
	recordDebug("info", "Mihomo", "[UDP] [fd12::1]:52975 --> dns.example:53 using DIRECT")
	recordDebug("info", "Mihomo", "[TCP] 100.64.3.17:49226 --> 192.168.0.2:7 using DIRECT")
	var report map[string]string
	for i := 0; i < 100; i++ {
		raw, _ := DebugCommand("read")
		if err := json.Unmarshal([]byte(raw), &report); err != nil {
			t.Fatal(err)
		}
		if strings.Count(report["output"], "[来源应用]") == 2 {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	text := report["output"]
	if !strings.Contains(text, warning+" · UID 12345 · App Name · org.example.app") ||
		!strings.Contains(text, "dns.example:53 using DIRECT · UID 22345") ||
		strings.Contains(text, "192.168.0.2:7 using DIRECT · UID") ||
		strings.Count(text, "[来源应用]") != 2 {
		t.Fatal("wrong, duplicated or missing socket owner")
	}
	_, _ = DebugCommand("stop")
	if owners.Load() != nil {
		t.Fatal("owner lookup still enabled after stop")
	}
}

func TestAttributionDoesNotGuessAmbiguousFlows(t *testing.T) {
	tr := &ownerTracker{flows: make(map[socketKey]*socketFlow), queue: make(chan *socketFlow, 8)}
	p := testSocketPacket(17, "100.64.0.2", "198.18.0.3", 12111, 443)
	for i := 0; i < 28; i++ {
		tr.observe(p[:i])
	}
	if len(tr.flows) != 0 {
		t.Fatal("truncated header accepted")
	}
	tr.observe(p)
	p[19] = 4
	tr.observe(p)
	if tr.match("[UDP] 100.64.0.2:12111 --> example.org:443 using DIRECT") != nil {
		t.Fatal("domain attributed despite conflicting addresses")
	}
}
