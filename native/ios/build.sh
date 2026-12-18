#!/bin/bash
set -euo pipefail
target=aarch64-apple-ios-sim
sdk=iphonesimulator
destination='generic/platform=iOS Simulator'
if [[ "${1:-}" == device ]]; then
    target=aarch64-apple-ios
    sdk=iphoneos
    destination='generic/platform=iOS'
fi
export IPHONEOS_DEPLOYMENT_TARGET=15.0
(cd native && cargo rustc --locked --release --target "$target" -p pixiu-ui --lib --crate-type staticlib)
host="$RUNNER_TEMP/Pixiu-$sdk"
python3 native/ios/stage.py "$host"
swift native/Icon.swift ios "$host/Shell"
cp "native/target/$target/release/libpixiu_ui.a" "$host/"
cd "$host"
xcodegen generate
xcodebuild build -quiet -project Pixiu.xcodeproj -scheme Pixiu -configuration Release \
 -destination "$destination" -derivedDataPath "$RUNNER_TEMP/Derived" \
 CURRENT_PROJECT_VERSION="$GITHUB_RUN_NUMBER" MARKETING_VERSION="$PIXIU_VERSION" \
 ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO
app="$RUNNER_TEMP/Derived/Build/Products/Release-$sdk/Pixiu.app"
test -f "$app/PlugIns/Tunnel.appex/Tunnel"
test -x "$app/Pixiu"
test "$(plutil -extract PixiuVersion raw "$app/Info.plist")" = "$PIXIU_VERSION_NAME"
test "$(plutil -extract CFBundleShortVersionString raw "$app/Info.plist")" = "$PIXIU_VERSION"
if find "$app" \( -iname '*netbird*logo*' -o -name 'button-*.json' -o -name '*Widget*.appex' -o -name 'Lottie*' -o -name 'index.html' \) | grep .; then exit 1; fi
strings "$app/Pixiu" > "$RUNNER_TEMP/pixiu-symbols"
if grep -E 'iOSMainView|iOSConnectionView|RouteTabView|FirstLaunchView|PixiuOverlay|完整 NetBird 客户端' "$RUNNER_TEMP/pixiu-symbols"; then exit 1; fi
if [[ "$sdk" == iphoneos ]]; then
    mkdir Payload
    cp -R "$app" Payload/
    ditto -c -k --keepParent Payload "$GITHUB_WORKSPACE/Pixiu-unsigned.ipa"
else
    ditto -c -k --keepParent "$app" "$GITHUB_WORKSPACE/Pixiu-simulator.zip"
fi
