package bridge

import (
	"os"
	"path/filepath"
	"testing"

	C "github.com/metacubex/mihomo/constant"
)

func TestPrepareHomeMakesMMDBPath(t *testing.T) {
	prev := C.Path.HomeDir()
	t.Cleanup(func() { C.SetHomeDir(prev) })

	home := filepath.Join(t.TempDir(), "mihomo")
	if err := PrepareHome(home); err != nil {
		t.Fatal(err)
	}
	if C.Path.HomeDir() != home {
		t.Fatalf("home %s", C.Path.HomeDir())
	}
	if _, err := os.Stat(home); err != nil {
		t.Fatal(err)
	}
	got := C.Path.MMDB()
	want := filepath.Join(home, "geoip.metadb")
	if got != want {
		t.Fatalf("mmdb path %q", got)
	}
}
