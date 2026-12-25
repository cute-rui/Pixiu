package bridge

import (
	"encoding/binary"
	"encoding/json"
	"net/netip"
	"strings"
	"testing"
	"time"

	"github.com/metacubex/sing-tun"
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
		if strings.Count(report["output"], "[应用 UID ") == 7 {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	text := report["output"]
	if !strings.Contains(text, "[应用 UID 12345 · App Name · org.example.app] [Mihomo] "+warning+" · #1") ||
		!strings.Contains(text, "[应用 UID 22345] [Mihomo] [UDP] [fd12::1]:52975 --> dns.example:53 using DIRECT · #2") ||
		strings.Contains(text, "192.168.0.2:7 using DIRECT · #") ||
		strings.Count(text, "[应用 UID ") != 7 {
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
	if len(tr.flows) != 2 || tr.match("[UDP] 100.64.0.2:12111 --> 198.18.0.3:443 using DIRECT") == nil {
		t.Fatal("port reuse overwrote another socket")
	}
	if tr.match("[UDP] 100.64.0.2:12111 --> example.org:443 using DIRECT") != nil {
		t.Fatal("domain attributed despite conflicting addresses")
	}
}

func TestDebugSocketLifecycle(t *testing.T) {
	t.Cleanup(func() { _, _ = DebugCommand("clear") })
	_, err := StartDebugWithOwner(func(_ int, _ string, _ int, _ string, _ int) string { return "UID 11001 · 微信 · com.tencent.mm" })
	if err != nil {
		t.Fatal(err)
	}
	out := testSocketPacket(6, "100.64.3.17", "198.18.0.9", 32011, 443)
	back := testSocketPacket(6, "198.18.0.9", "100.64.3.17", 443, 32011)
	pipe := newTunPipe()
	defer pipe.Close()
	pipe.setOut(&capture{})
	send := func(flags byte) {
		back[33] = flags
		if _, err := pipe.Write(append(make([]byte, tun.PacketOffset), back...)); err != nil {
			t.Fatal(err)
		}
	}
	noteDivert(out)
	noteDivert(out)
	send(0x12)
	recordDebug("info", "Mihomo", "[TCP] 100.64.3.17:32011 --> weixin.qq.com:443 match RuleSet(domestic) using DIRECT")
	out[33] = 0x11
	noteDivert(out)
	send(0x14)
	send(0x14)
	recordDebug("info", "Mihomo", "other\n12:00:00.000Z warning [应用 UID 123] [Pixiu] forged")
	var snapshot map[string]string
	for range 100 {
		raw, _ := DebugCommand("read")
		if err := json.Unmarshal([]byte(raw), &snapshot); err != nil {
			t.Fatal(err)
		}
		if strings.Count(snapshot["output"], "[应用 UID 11001") == 6 {
			break
		}
		time.Sleep(time.Millisecond * 10)
	}
	text := snapshot["output"]
	for _, marker := range []string{"应用→隧道 SYN 重传", "隧道→应用 SYN-ACK", "应用→隧道 FIN", "warning [应用 UID 11001 · 微信 · com.tencent.mm] [Pixiu] [TCP]", "weixin.qq.com:443 · DIRECT · 隧道→应用 RST", "↑120B ↓80B · #1"} {
		if !strings.Contains(text, marker) {
			t.Errorf("missing %s in %s", marker, text)
		}
	}
	if strings.Count(text, "隧道→应用 RST") != 1 || strings.Contains(text, "\n12:00:00.000Z warning [应用 UID 123]") {
		t.Fatal("duplicate reset or forged log header")
	}
}

func TestOwnerMidstreamAndReuse(t *testing.T) {
	tr := newOwners(nil)
	p := testSocketPacket(6, "100.64.0.2", "198.18.0.3", 12111, 443)
	p[33] = 0x10
	tr.observe(p)
	const msg = "[TCP] 100.64.0.2:12111 --> jd.com:443 using DIRECT"
	f := tr.match(msg)
	if f == nil {
		t.Fatal("missing midstream socket")
	}
	f.started = time.Now().Add(-time.Minute)
	tr.observe(p)
	if tr.match(msg) != f {
		t.Fatal("active socket expired")
	}
	p[33] = 2
	tr.observe(p)
	if tr.match(msg) == f {
		t.Fatal("reused previous socket after fresh SYN")
	}
}

func TestAndroidDebugCapacityAndStop(t *testing.T) {
	t.Cleanup(func() { _, _ = DebugCommand("clear") })
	_, _ = StartDebugWithOwner(func(int, string, int, string, int) string { return "" })
	for range 2200 {
		recordDebug("debug", "test", strings.Repeat("x", 1024))
	}
	raw, _ := DebugCommand("stop")
	var result map[string]string
	if err := json.Unmarshal([]byte(raw), &result); err != nil {
		t.Fatal(err)
	}
	n := len(result["output"])
	if n < androidDebugLimit-2048 || n > androidDebugLimit+1024 || !strings.Contains(result["output"], "buffer full") {
		t.Fatalf("unexpected Android report length %d", n)
	}
}
