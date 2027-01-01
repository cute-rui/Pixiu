package bridge

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"sync"
	"syscall"
	"time"

	"github.com/metacubex/mihomo/component/mmdb"
	"github.com/metacubex/mihomo/config"
	C "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/log"
)

const maxGeoSize = 128 << 20

var geoMu sync.Mutex

type geoFile struct {
	path, url string
	valid     func(string) bool
	required  bool
}

// V2Ray lists are length-delimited protobuf records. Walk all the boundaries
// (including the tail after CN) without loading the entire list into memory.
// Mihomo checks for a CN entry when it initializes either DAT format.
func validGeoList(path string) bool {
	f, err := os.Open(path)
	if err != nil {
		return false
	}
	defer f.Close()
	r := bufio.NewReader(f)
	cn := false
	for {
		tag, err := r.ReadByte()
		if err == io.EOF {
			return cn
		}
		if err != nil || tag != 10 {
			return false
		}
		size, err := binary.ReadUvarint(r)
		if err != nil || size < 4 || size > maxGeoSize {
			return false
		}
		header, err := r.Peek(4)
		if err != nil || header[0] != 10 {
			return false
		}
		if header[1] == 2 && bytes.EqualFold(header[2:], []byte("CN")) {
			cn = true
		}
		if _, err := r.Discard(int(size)); err != nil {
			return false
		}
	}
}

// Bootstrap between Mihomo's decode and parse stages. This uses its actual
// defaults, filenames and per-profile geox-url overrides, before any rules
// can trigger its built-in direct download.
func (e *Engine) prepareGeo(raw *config.RawConfig, yaml []byte) error {
	geoMu.Lock()
	defer geoMu.Unlock()
	urls := raw.GeoXUrl
	geoIP := bytes.Contains(yaml, []byte("GEOIP")) || len(raw.DNS.Fallback) != 0 && raw.DNS.FallbackFilter.GeoIP
	files := []geoFile{}
	if raw.GeodataMode {
		files = append(files, geoFile{C.Path.GeoIP(), urls.GeoIp, validGeoList, geoIP})
	} else {
		files = append(files, geoFile{C.Path.MMDB(), urls.Mmdb, mmdb.Verify, geoIP})
	}
	files = append(files, geoFile{C.Path.ASN(), urls.ASN, mmdb.Verify, bytes.Contains(yaml, []byte("IP-ASN"))})
	if bytes.Contains(yaml, []byte("GEOSITE")) || bytes.Contains(yaml, []byte("geosite:")) || len(raw.DNS.FallbackFilter.GeoSite) != 0 {
		files = append(files, geoFile{C.Path.GeoSite(), urls.GeoSite, validGeoList, true})
	}
	e.mu.Lock()
	protect, stay := e.protect, e.stayLocked()
	e.mu.Unlock()
	iface := physicalInterface()
	d := &net.Dialer{Timeout: 8 * time.Second, Control: func(network, address string, c syscall.RawConn) error {
		return controlSocket(network, address, c, stay, protect, iface)
	}}
	direct := &http.Client{Transport: &http.Transport{DialContext: d.DialContext, TLSHandshakeTimeout: 8 * time.Second, ResponseHeaderTimeout: 10 * time.Second}}
	defer direct.CloseIdleConnections()
	return fetchGeo(files, raw.Proxy, nodeHTTP, direct)
}

type openNode func(map[string]any) (*http.Client, func(), error)

func fetchGeo(files []geoFile, nodes []map[string]any, open openNode, direct *http.Client) error {
	first := 0
	for _, file := range files {
		if file.valid(file.path) {
			continue
		}
		name := filepath.Base(file.path)
		log.Infoln("Pixiu: preparing %s", name)
		// Reuse the last working route first for subsequent files. Give
		// DIRECT its own time budget even for a large dead subscription.
		ctx, cancel := context.WithTimeout(context.Background(), 45*time.Second)
		downloaded := false
		for offset := 0; offset < len(nodes) && ctx.Err() == nil; offset++ {
			i := (first + offset) % len(nodes)
			client, closeNode, err := open(nodes[i])
			if err != nil {
				continue
			}
			err = file.download(ctx, client)
			closeNode()
			if err == nil {
				first, downloaded = i, true
				log.Infoln("Pixiu: verified %s via proxy #%d", name, i+1)
				break
			}
			// Network errors can contain the private download URL.
			log.Warnln("Pixiu: %s failed via proxy #%d", name, i+1)
		}
		cancel()
		if downloaded {
			continue
		}
		log.Infoln("Pixiu: trying %s via DIRECT", name)
		if err := file.download(context.Background(), direct); err != nil {
			log.Warnln("Pixiu: failed to initialize %s via proxies and DIRECT", name)
			if file.required {
				return fmt.Errorf("无法下载或校验 %s，请检查节点和直连网络", name)
			}
		} else {
			log.Infoln("Pixiu: verified %s via DIRECT", name)
		}
	}
	return nil
}

func (g geoFile) download(ctx context.Context, client *http.Client) error {
	ctx, cancel := context.WithTimeout(ctx, 35*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, g.url, nil)
	if err != nil || req.URL.Scheme != "https" || req.URL.User != nil {
		return errors.New("invalid geodata URL")
	}
	client.CheckRedirect = func(req *http.Request, via []*http.Request) error {
		return subscriptionRedirect(req.URL, len(via))
	}
	resp, err := client.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK || resp.ContentLength > maxGeoSize {
		return errors.New("unexpected geodata response")
	}
	tmp, err := os.CreateTemp(filepath.Dir(g.path), ".pixiu-geo-*")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	n, copyErr := io.Copy(tmp, io.LimitReader(resp.Body, maxGeoSize+1))
	if err := tmp.Close(); err != nil {
		return err
	}
	if copyErr != nil || n == 0 || n > maxGeoSize || (resp.ContentLength >= 0 && n != resp.ContentLength) || !g.valid(tmp.Name()) {
		return errors.New("incomplete or invalid geodata")
	}
	return os.Rename(tmp.Name(), g.path)
}
