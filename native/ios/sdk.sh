#!/bin/bash
# Build from a disposable, physical source tree. No edits in the checkout.
set -eu
dest="$RUNNER_TEMP/pixiu-sdk"
mkdir -p "$dest"
cp -R netbird bridge "$dest/"
cp native/ios/profile.go "$dest/netbird/client/ios/NetBirdSDK/pixiu_profile.go"
sed "s/^package android$/package NetBirdSDK/" native/mobile/control.go > "$dest/netbird/client/ios/NetBirdSDK/pixiu_control.go"
cd "$dest/netbird"
version=$(go list -m -f '{{.Version}}' golang.org/x/mobile)
go install "golang.org/x/mobile/cmd/gomobile@$version" "golang.org/x/mobile/cmd/gobind@$version"
gomobile bind -target=ios/arm64,iossimulator/arm64 -tags no_zerotier,no_easytier,no_tailscale \
 -bundleid=io.netbird.framework -ldflags="-s -w -checklinkname=0" \
 -o "$GITHUB_WORKSPACE/ios-client/NetBirdSDK.xcframework" ./client/ios/NetBirdSDK
