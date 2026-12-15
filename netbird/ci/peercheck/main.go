// Command peercheck counts peers visible to one stable CI peer and reports
// whether a peer with the DNS label "sjc" is among them.
// Credentials and the management address are read from the environment and
// are never written to stdout or stderr.
package main

import (
	"context"
	"crypto/sha256"
	"io"
	"os"
	"strings"
	"time"

	log "github.com/sirupsen/logrus"
	"golang.zx2c4.com/wireguard/wgctrl/wgtypes"
	"google.golang.org/grpc/codes"
	gstatus "google.golang.org/grpc/status"

	"github.com/netbirdio/netbird/client/system"
	mgm "github.com/netbirdio/netbird/shared/management/client"
	"github.com/netbirdio/netbird/shared/management/proto"
)

func main() {
	log.SetOutput(io.Discard)
	log.SetLevel(log.PanicLevel)

	setupKey := os.Getenv("NB_SETUP_KEY")
	mgmtURL := os.Getenv("NB_MGMT_URL")
	if setupKey == "" || mgmtURL == "" {
		os.Stderr.WriteString("missing management credentials\n")
		os.Exit(1)
	}

	ctx, cancel := context.WithTimeout(context.Background(), 45*time.Second)
	defer cancel()

	count, found, err := check(ctx, mgmtURL, setupKey)
	if err != nil {
		os.Stderr.WriteString("peer check failed\n")
		os.Exit(1)
	}
	presence := "absent"
	if found {
		presence = "present"
	}
	os.Stdout.WriteString("peers=" + itoa(count) + "\nsjc=" + presence + "\n")
	if !found {
		os.Exit(1)
	}
}

func check(ctx context.Context, mgmtURL, setupKey string) (int, bool, error) {
	host, tlsOn, err := managementHost(mgmtURL)
	if err != nil {
		return 0, false, err
	}
	key := stableKey(setupKey)
	client, err := mgm.NewClient(ctx, host, key, tlsOn)
	if err != nil {
		return 0, false, err
	}
	defer client.Close()

	info := &system.Info{Hostname: "pixiu-ci", GoOS: "linux", OS: "linux", Platform: "linux"}
	if _, err = client.Login(info, nil, nil); err != nil {
		if s, ok := gstatus.FromError(err); !ok || s.Code() != codes.PermissionDenied {
			return 0, false, err
		}
		if _, err = client.Register(setupKey, "", info, nil, nil); err != nil {
			return 0, false, err
		}
	}

	labels := map[string]struct{}{}
	syncCtx, syncCancel := context.WithCancel(ctx)
	defer syncCancel()
	err = client.Sync(syncCtx, func(context.Context) *system.Info { return info }, func(msg *proto.SyncResponse) error {
		collectLabels(msg, labels)
		syncCancel()
		return nil
	})
	if err != nil && syncCtx.Err() == nil && ctx.Err() == nil {
		return 0, false, err
	}
	if len(labels) == 0 && err != nil {
		return 0, false, err
	}
	_, found := labels["sjc"]
	return len(labels), found, nil
}

func collectLabels(msg *proto.SyncResponse, labels map[string]struct{}) {
	if msg == nil {
		return
	}
	if nm := msg.GetNetworkMap(); nm != nil {
		for _, peer := range nm.GetRemotePeers() {
			addLabel(labels, peer.GetFqdn())
		}
		for _, peer := range nm.GetOfflinePeers() {
			addLabel(labels, peer.GetFqdn())
		}
	}
	if env := msg.GetNetworkMapEnvelope(); env != nil {
		if full := env.GetFull(); full != nil {
			for _, peer := range full.GetPeers() {
				addLabel(labels, peer.GetDnsLabel())
			}
		}
	}
}

func addLabel(labels map[string]struct{}, name string) {
	label := strings.ToLower(strings.TrimSpace(name))
	if i := strings.IndexByte(label, '.'); i >= 0 {
		label = label[:i]
	}
	if label == "" || label == "pixiu-ci" {
		return
	}
	labels[label] = struct{}{}
}

// stableKey is one WireGuard identity for every CI run, derived from the
// setup key so the management server keeps a single peer.
func stableKey(setupKey string) wgtypes.Key {
	sum := sha256.Sum256([]byte("pixiu-ci-peer-v1\n" + setupKey))
	sum[0] &= 248
	sum[31] = (sum[31] & 127) | 64
	key, err := wgtypes.NewKey(sum[:])
	if err != nil {
		return wgtypes.Key{}
	}
	return key
}

func managementHost(raw string) (string, bool, error) {
	raw = strings.TrimSpace(raw)
	tlsOn := true
	host := raw
	switch {
	case strings.HasPrefix(raw, "https://"):
		host = strings.TrimPrefix(raw, "https://")
	case strings.HasPrefix(raw, "http://"):
		host = strings.TrimPrefix(raw, "http://")
		tlsOn = false
	}
	host = strings.TrimRight(host, "/")
	if host == "" || strings.Contains(host, "/") {
		return "", false, errBadURL
	}
	if !strings.Contains(host, ":") {
		if tlsOn {
			host += ":443"
		} else {
			host += ":80"
		}
	}
	return host, tlsOn, nil
}

var errBadURL = errString("management address is unusable")

type errString string

func (e errString) Error() string { return string(e) }

func itoa(n int) string {
	if n == 0 {
		return "0"
	}
	var b [16]byte
	i := len(b)
	for n > 0 {
		i--
		b[i] = byte('0' + n%10)
		n /= 10
	}
	return string(b[i:])
}
