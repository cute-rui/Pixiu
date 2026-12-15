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

func TestAddLabelMatchesSJC(t *testing.T) {
	labels := map[string]struct{}{}
	addLabel(labels, "sjc.netbird.local")
	addLabel(labels, "pixiu-ci.netbird.local")
	addLabel(labels, "")
	if _, ok := labels["sjc"]; !ok {
		t.Fatal("sjc label missing")
	}
	if _, ok := labels["pixiu-ci"]; ok {
		t.Fatal("the CI peer must not be counted")
	}
	if len(labels) != 1 {
		t.Fatalf("count = %d", len(labels))
	}
}

func TestManagementHostAddsTLSPort(t *testing.T) {
	host, tlsOn, err := managementHost("https://management.example")
	if err != nil || !tlsOn || host != "management.example:443" {
		t.Fatalf("host=%s tls=%v err=%v", host, tlsOn, err)
	}
}
