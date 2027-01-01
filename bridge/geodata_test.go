package bridge

import (
	"context"
	"crypto/tls"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"testing"
)

type geoRoundTrip func(*http.Request) (*http.Response, error)

func (fn geoRoundTrip) RoundTrip(req *http.Request) (*http.Response, error) { return fn(req) }

func TestGeoFallbackAndCache(t *testing.T) {
	for _, tc := range []struct {
		name, success string
		want          []string
	}{
		{"first proxy", "one", []string{"one", "one"}},
		{"retry proxy and prefer winner", "two", []string{"one", "two", "two"}},
		{"only then direct", "direct", []string{"one", "two", "direct", "one", "two", "direct"}},
		{"all failed", "", []string{"one", "two", "direct"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			var attempts []string
			client := func(route string) *http.Client {
				return &http.Client{Transport: geoRoundTrip(func(req *http.Request) (*http.Response, error) {
					attempts = append(attempts, route)
					body := "database"
					if route != tc.success {
						if route == "one" {
							return nil, io.ErrUnexpectedEOF
						}
						if route == "two" {
							body = "<html>block</html>"
						} else {
							body = "data"
						}
					}
					return &http.Response{StatusCode: 200, ContentLength: 8, Body: io.NopCloser(strings.NewReader(body))}, nil
				})}
			}
			open := func(node map[string]any) (*http.Client, func(), error) {
				return client(str(node["name"])), func() {}, nil
			}
			valid := func(path string) bool { b, _ := os.ReadFile(path); return string(b) == "database" }
			files := []geoFile{
				{filepath.Join(dir, "geoip.metadb"), "https://example.org/db", valid, true},
				{filepath.Join(dir, "ASN.mmdb"), "https://example.org/asn", valid, true},
			}
			if err := os.WriteFile(files[0].path, []byte("partial"), 0600); err != nil {
				t.Fatal(err)
			}
			nodes := []map[string]any{{"name": "one"}, {"name": "two"}}
			load := func() error { return fetchGeo(files, nodes, open, client("direct")) }
			err := load()
			if tc.success == "" {
				b, _ := os.ReadFile(files[0].path)
				if err == nil || string(b) != "partial" {
					t.Fatal("failed download replaced the old file")
				}
			} else if err != nil || !valid(files[0].path) || !valid(files[1].path) || load() != nil {
				t.Fatalf("missing or corrupt cache: %v", err)
			}
			if !slices.Equal(attempts, tc.want) {
				t.Fatalf("download order %v, want %v", attempts, tc.want)
			}
			if files, _ := filepath.Glob(filepath.Join(dir, ".pixiu-geo-*")); len(files) != 0 {
				t.Fatal("temporary file leaked")
			}
		})
	}
}

func TestGeoListChecksTail(t *testing.T) {
	path := filepath.Join(t.TempDir(), "GeoSite.dat")
	for _, tc := range []struct {
		body  string
		valid bool
	}{
		{"\x0a\x04\x0a\x02CN", true},
		{"\x0a\x04\x0a\x02CN\x0a\x09\x0a\x02US", false},
		{"<html>", false},
	} {
		if err := os.WriteFile(path, []byte(tc.body), 0600); err != nil {
			t.Fatal(err)
		}
		if validGeoList(path) != tc.valid {
			t.Errorf("bad validation for %q", tc.body)
		}
	}
}

func TestNodeHTTPThroughProxy(t *testing.T) {
	// The target has no public DNS record. Only the CONNECT proxy can
	// reach it, so accidental direct dials will fail.
	target := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/ok" {
			w.WriteHeader(204)
			return
		}
		http.Redirect(w, r, "/ok", 302)
	}))
	defer target.Close()
	proxy := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "CONNECT" || r.Host != "example.com:443" {
			t.Errorf("wrong proxy request: %s %s", r.Method, r.Host)
			w.WriteHeader(400)
			return
		}
		out, err := net.Dial("tcp", target.Listener.Addr().String())
		if err != nil {
			t.Error(err)
			return
		}
		defer out.Close()
		in, _, err := w.(http.Hijacker).Hijack()
		if err != nil {
			t.Error(err)
			return
		}
		defer in.Close()
		io.WriteString(in, "HTTP/1.1 200 Connection Established\r\n\r\n")
		go io.Copy(out, in)
		io.Copy(in, out)
	}))
	defer proxy.Close()
	host, rawPort, _ := net.SplitHostPort(proxy.Listener.Addr().String())
	port, _ := strconv.Atoi(rawPort)
	client, stop, err := nodeHTTP(map[string]any{"name": "probe", "type": "http", "server": host, "port": port})
	if err != nil {
		t.Fatal(err)
	}
	defer stop()
	client.Transport.(*http.Transport).TLSClientConfig = &tls.Config{RootCAs: target.Client().Transport.(*http.Transport).TLSClientConfig.RootCAs}
	if ms, err := measureNode(context.Background(), client, "https://example.com/ok", 204); err != nil || ms < 1 {
		t.Fatalf("probe %d %v", ms, err)
	}
	if _, err := measureNode(context.Background(), client, "https://example.com/redirect", 204); err == nil {
		t.Fatal("redirect should not pass")
	}
	if _, err := TestNode(context.Background(), map[string]any{"type": "direct"}); err == nil {
		t.Fatal("DIRECT should not pass")
	}
}
