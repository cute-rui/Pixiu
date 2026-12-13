//go:build android || ios || pixiu_support_test

package pixiu

import (
	"strings"
	"testing"
	"time"

	mlog "github.com/metacubex/mihomo/log"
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

func TestSupportLogSkipsMihomoDuplicate(t *testing.T) {
	const probe = "pixiu-mihomo-dup-probe"
	mlog.Infoln("%s", probe)
	deadline := time.Now().Add(2 * time.Second)
	var doc string
	for {
		doc = SupportLog()
		clashEnd := strings.Index(doc, "\n# netbird\n")
		if clashEnd > 0 && strings.Contains(doc[:clashEnd], probe) {
			if strings.Contains(doc[clashEnd:], probe) {
				t.Fatalf("netbird section repeated a mihomo line:\n%s", doc[clashEnd:])
			}
			return
		}
		if time.Now().After(deadline) {
			t.Fatalf("support log = %q", doc)
		}
		time.Sleep(20 * time.Millisecond)
	}
}
