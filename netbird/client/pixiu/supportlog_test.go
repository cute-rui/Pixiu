//go:build android || ios || pixiu_support_test

package pixiu

import (
	"strings"
	"testing"

	log "github.com/sirupsen/logrus"
)

func TestSupportLogHasClashAndNetBird(t *testing.T) {
	const probe = "pixiu-support-log-probe"
	log.Info(probe)
	doc := SupportLog()
	netbird := strings.Index(doc, "\n# netbird\n")
	if !strings.HasPrefix(doc, "# clash\n") || netbird < 0 || !strings.Contains(doc[netbird:], probe) {
		t.Fatalf("support log = %q", doc)
	}
}
