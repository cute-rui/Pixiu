package bridge

import (
	"bytes"
	"encoding/binary"
	"io"
	"testing"

	"github.com/metacubex/sing-tun"
)

func TestPipeFrameOwnership(t *testing.T) {
	pipe := newTunPipe()
	defer pipe.Close()
	var frames [][]byte
	for i, size := range []int{40, 128, 129, 1420, 1536, 1537, cmfaMTU} {
		src := bytes.Repeat([]byte{byte(i)}, size)
		copy(src, tcpSyn())
		binary.BigEndian.PutUint16(src[2:4], uint16(size))
		expected := bytes.Clone(src)
		if err := pipe.inject(src); err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(src, expected) {
			t.Fatal("modified the host packet")
		}
		clear(src)
		fixOutboundChecksums(expected)
		frames = append(frames, expected)
	}
	got := make([]byte, tun.PacketOffset+cmfaMTU)
	for _, want := range frames {
		n, err := pipe.Read(got)
		if err != nil || n != tun.PacketOffset+len(want) || !bytes.Equal(got[tun.PacketOffset:n], want) {
			t.Fatalf("queued packet length %d: %v", len(want), err)
		}
	}
	back := &capture{}
	pipe.setOut(back)
	reply := append(make([]byte, tun.PacketOffset), tcpSyn()...)
	before := bytes.Clone(reply)
	if _, err := pipe.Write(reply); err != nil || !bytes.Equal(reply, before) || !bytes.Equal(back.first(), frames[0]) {
		t.Fatalf("return packet: %v", err)
	}
}

func TestPipeQueueAndClose(t *testing.T) {
	pipe := newTunPipe()
	for range cap(pipe.in) {
		if err := pipe.inject(tcpSyn()); err != nil {
			t.Fatal(err)
		}
	}
	if pipe.inject(tcpSyn()) != errStackDown {
		t.Fatal("accepted packet on full queue")
	}
	if _, err := pipe.Read(nil); err != io.ErrShortBuffer {
		t.Fatal("missing short read error")
	}
	pipe.Close()
	if pipe.inject(tcpSyn()) != errStackDown {
		t.Fatal("accepted packet after close")
	}
	for range cap(pipe.in) - 1 {
		if _, err := pipe.Read(make([]byte, 128)); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := pipe.Read(nil); err != io.EOF {
		t.Fatal("missing EOF")
	}
}

// Compare the original per-packet work with the same queue, checksum and
// reader copy on the current path. No real traffic or external servers.
func BenchmarkDivert(b *testing.B) {
	frame := make([]byte, 1400)
	copy(frame, tcpSyn())
	binary.BigEndian.PutUint16(frame[2:4], uint16(len(frame)))
	for _, mode := range []string{"copy", "reuse"} {
		b.Run(mode, func(b *testing.B) {
			pipe := newTunPipe()
			defer pipe.Close()
			buf := make([]byte, tun.PacketOffset+len(frame))
			for b.Loop() {
				if mode == "copy" {
					dst, _ := packetDestination(frame)
					noteOnce("divert:"+dst.String(), "pixiu divert "+dst.String())
					proto := packetProtocol(frame)
					noteOnce("divert-proto:"+proto, "pixiu divert "+proto)
					pkt := append([]byte(nil), frame...)
					fixOutboundChecksums(pkt)
					pipe.mu.Lock()
					pipe.in <- pkt
					pipe.mu.Unlock()
					copy(buf[tun.PacketOffset:], <-pipe.in)
				} else {
					noteDivert(frame)
					if err := pipe.inject(frame); err != nil {
						b.Fatal(err)
					}
					if _, err := pipe.Read(buf); err != nil {
						b.Fatal(err)
					}
				}
			}
		})
	}
}

func TestChecksumsLeaveFragmentedTransportIntact(t *testing.T) {
	for _, proto := range []byte{6, 17} {
		for _, fragment := range []uint16{0x2000, 0x2001, 1} {
			p := append(tcpSyn(), 1, 2, 3, 4)
			p[9] = proto
			binary.BigEndian.PutUint16(p[2:], uint16(len(p)))
			binary.BigEndian.PutUint16(p[6:], fragment)
			binary.BigEndian.PutUint16(p[36:], 0x7654)
			binary.BigEndian.PutUint16(p[26:], 0x1234)
			transport := bytes.Clone(p[20:])
			fixOutboundChecksums(p)
			if inetChecksum(p[:20]) != 0 || !bytes.Equal(transport, p[20:]) {
				t.Fatalf("damaged transport header or payload for proto %d fragment %x", proto, fragment)
			}
		}
	}
}
