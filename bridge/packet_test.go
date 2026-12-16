package bridge

import (
	"bytes"
	"encoding/binary"
	"net/netip"
	"os"
	"sync"
	"testing"
	"time"
)

func TestMain(m *testing.M) {
	os.Setenv("PIXIU_CMFA_TEST_PREFIX", "1")
	os.Exit(m.Run())
}

type capture struct {
	mu      sync.Mutex
	packets [][]byte
}

func (c *capture) Write(p []byte) (int, error) {
	c.mu.Lock()
	c.packets = append(c.packets, append([]byte(nil), p...))
	c.mu.Unlock()
	return len(p), nil
}

func (c *capture) count() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return len(c.packets)
}

func (c *capture) first() []byte {
	c.mu.Lock()
	defer c.mu.Unlock()
	if len(c.packets) == 0 {
		return nil
	}
	return append([]byte(nil), c.packets[0]...)
}

// tcpSyn is an IPv4 SYN with the checksums left at zero, which is what
// Android's VpnService TUN presents when checksum offload is on.
func tcpSyn() []byte {
	pkt := make([]byte, 40)
	pkt[0] = 0x45
	binary.BigEndian.PutUint16(pkt[2:4], 40)
	pkt[8] = 64
	pkt[9] = 6
	copy(pkt[12:16], []byte{10, 0, 0, 2})
	copy(pkt[16:20], []byte{1, 2, 3, 4})
	binary.BigEndian.PutUint16(pkt[20:22], 12345)
	binary.BigEndian.PutUint16(pkt[22:24], 443)
	binary.BigEndian.PutUint32(pkt[24:28], 1)
	pkt[32] = 5 << 4
	pkt[33] = 0x02
	binary.BigEndian.PutUint16(pkt[34:36], 65535)
	return pkt
}

func TestOffloadedTCPSynIsAnswered(t *testing.T) {
	var stack packetStack
	back := &capture{}
	stack.setReturn(back)
	if err := stack.start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(stack.stop)
	if err := stack.inject(tcpSyn()); err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(time.Second)
	var pkt []byte
	for time.Now().Before(deadline) {
		pkt = back.first()
		if pkt != nil {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	if pkt == nil {
		t.Fatal("tun packet with offloaded checksums was dropped")
	}
	// The userspace stack answers the client directly. Source is the original
	// destination, and the checksum has to be valid for the kernel to accept it.
	client := []byte{10, 0, 0, 2}
	server := []byte{1, 2, 3, 4}
	if len(pkt) < 40 || !bytes.Equal(pkt[12:16], server) || !bytes.Equal(pkt[16:20], client) {
		t.Fatalf("TCP reply was not addressed back to the client")
	}
	if pkt[33]&0x12 == 0 {
		t.Fatal("TCP reply was not a handshake packet")
	}
	if !ipv4HeaderOK(pkt) || !transportOK(pkt) {
		t.Fatal("TCP reply checksum is not valid")
	}
}

// TestProbeHostDNSIsAnswered drives the phone path: the return writer is
// installed, the profile is applied (which closes the stack), the node is
// selected, and the stack is reopened the way Android does after rebuilding
// the tun. The query is addressed to DNSAddress, which is where the VPN
// sends it, and the reply has to come back on that writer with the host's
// A record.
func TestProbeHostDNSIsAnswered(t *testing.T) {
	if err := PrepareHome(t.TempDir()); err != nil {
		t.Fatal(err)
	}
	e := &Engine{}
	t.Cleanup(e.Stop)
	back := &capture{}
	e.SetReturnWriter(back)
	raw, err := RuleProfile("100.64.8.8", 8388, "rc4-md5", "unit-secret")
	if err != nil {
		t.Fatal(err)
	}
	raw = append(raw, []byte("hosts:\n  probe.pixiu.test: 203.0.113.10\ndns:\n  enable: true\n  enhanced-mode: redir-host\n  nameserver:\n    - 1.1.1.1\n")...)
	if _, err := e.ApplySubscription(raw, ""); err != nil {
		t.Fatal(err)
	}
	e.SetProtectFunc(func(int) bool { return true })
	if err := e.Select("sjc"); err != nil {
		t.Fatal(err)
	}
	if err := e.Restack(); err != nil {
		t.Fatal(err)
	}
	portal := netip.MustParseAddr(DNSAddress)
	if err := e.WritePacket(dnsQuery(portal)); err != nil {
		t.Fatal(err)
	}
	want := []byte{203, 0, 113, 10}
	deadline := time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		if pkt := back.dnsReply(portal, want); pkt != nil {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatalf("probe.pixiu.test was not answered from %s (%d packets)", portal, back.count())
}

func (c *capture) dnsReply(src netip.Addr, record []byte) []byte {
	from := src.As4()
	c.mu.Lock()
	defer c.mu.Unlock()
	for _, pkt := range c.packets {
		if len(pkt) < 28 || pkt[0]>>4 != 4 || pkt[9] != 17 {
			continue
		}
		if !bytes.Equal(pkt[12:16], from[:]) {
			continue
		}
		if binary.BigEndian.Uint16(pkt[20:22]) != 53 {
			continue
		}
		if bytes.Contains(pkt[28:], record) {
			if !ipv4HeaderOK(pkt) || !transportOK(pkt) {
				return nil
			}
			return pkt
		}
	}
	return nil
}

// dnsQuery is one UDP/53 A question for probe.pixiu.test. Checksums stay
// zero, which is how Android's VpnService presents an offloaded packet.
func dnsQuery(dst netip.Addr) []byte {
	name := []byte{
		5, 'p', 'r', 'o', 'b', 'e',
		5, 'p', 'i', 'x', 'i', 'u',
		4, 't', 'e', 's', 't', 0,
	}
	msg := make([]byte, 12+len(name)+4)
	binary.BigEndian.PutUint16(msg[0:2], 0x1a2b)
	binary.BigEndian.PutUint16(msg[2:4], 0x0100)
	binary.BigEndian.PutUint16(msg[4:6], 1)
	copy(msg[12:], name)
	off := 12 + len(name)
	binary.BigEndian.PutUint16(msg[off:off+2], 1)
	binary.BigEndian.PutUint16(msg[off+2:off+4], 1)

	udpLen := 8 + len(msg)
	total := 20 + udpLen
	pkt := make([]byte, total)
	pkt[0] = 0x45
	binary.BigEndian.PutUint16(pkt[2:4], uint16(total))
	pkt[8] = 64
	pkt[9] = 17
	copy(pkt[12:16], []byte{10, 0, 0, 2})
	to := dst.As4()
	copy(pkt[16:20], to[:])
	binary.BigEndian.PutUint16(pkt[20:22], 12345)
	binary.BigEndian.PutUint16(pkt[22:24], 53)
	binary.BigEndian.PutUint16(pkt[24:26], uint16(udpLen))
	copy(pkt[28:], msg)
	return pkt
}

func ipv4HeaderOK(pkt []byte) bool {
	if len(pkt) < 20 || pkt[0]>>4 != 4 {
		return false
	}
	ihl := int(pkt[0]&0x0f) * 4
	if ihl < 20 || len(pkt) < ihl {
		return false
	}
	return onesSum(pkt[:ihl]) == 0xffff
}

func transportOK(pkt []byte) bool {
	ihl := int(pkt[0]&0x0f) * 4
	total := int(binary.BigEndian.Uint16(pkt[2:4]))
	if total < ihl || total > len(pkt) {
		return false
	}
	seg := pkt[ihl:total]
	proto := pkt[9]
	if proto != 6 && proto != 17 {
		return false
	}
	sum := uint32(proto) + uint32(len(seg))
	sum += wordSum(pkt[12:20])
	sum += wordSum(seg)
	for sum > 0xffff {
		sum = (sum & 0xffff) + (sum >> 16)
	}
	return sum == 0xffff
}

func onesSum(b []byte) uint32 {
	sum := wordSum(b)
	for sum > 0xffff {
		sum = (sum & 0xffff) + (sum >> 16)
	}
	return sum
}
