package main

import "testing"

func TestStableKeyIsStable(t *testing.T) {
	a := stableKey("not-a-real-setup-key")
	b := stableKey("not-a-real-setup-key")
	if a.PublicKey().String() != b.PublicKey().String() {
		t.Fatal("the same setup key must produce one peer identity")
	}
	if stableKey("other").PublicKey().String() == a.PublicKey().String() {
		t.Fatal("different setup keys must not share a peer identity")
	}
}

func TestRememberKeepsSJCOverlay(t *testing.T) {
	addrs := map[string]string{}
	remember(addrs, "sjc.netbird.local", "100.64.8.8")
	remember(addrs, "pixiu-ci.netbird.local", "100.64.0.2")
	remember(addrs, "sjc.netbird.local", "1.2.3.4")
	remember(addrs, "", "100.64.0.3")
	if addrs["sjc"] != "100.64.8.8" {
		t.Fatalf("sjc = %q", addrs["sjc"])
	}
	if _, ok := addrs["pixiu-ci"]; ok {
		t.Fatal("the CI peer must not be counted")
	}
	if len(addrs) != 1 {
		t.Fatalf("count = %d", len(addrs))
	}
}

func TestManagementHostAddsTLSPort(t *testing.T) {
	host, tlsOn, err := managementHost("https://management.example")
	if err != nil || !tlsOn || host != "management.example:443" {
		t.Fatalf("host=%s tls=%v err=%v", host, tlsOn, err)
	}
}
