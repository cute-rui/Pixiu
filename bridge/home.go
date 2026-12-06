package bridge

import (
	"errors"
	"os"
	"strings"

	C "github.com/metacubex/mihomo/constant"
)

// PrepareHome makes Mihomo's home directory exist and selects it.
// Country.mmdb is downloaded into that directory. If it is missing, Mihomo
// looks up the path with ReadDir and, on failure, tries to create a file at
// an empty path.
func PrepareHome(dir string) error {
	dir = strings.TrimSpace(dir)
	if dir == "" {
		dir = C.Path.HomeDir()
	}
	if dir == "" {
		return errors.New("mihomo home directory is not set")
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	C.SetHomeDir(dir)
	return nil
}
