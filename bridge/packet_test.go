package bridge

import (
	"encoding/binary"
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
	for time.Now().Before(deadline) {
		if back.count() > 0 {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatal("tun packet with offloaded checksums was dropped")
}
