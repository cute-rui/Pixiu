#!/bin/bash
set -euo pipefail
target=aarch64-apple-ios-sim
export IPHONEOS_DEPLOYMENT_TARGET=15.0
(cd native && cargo rustc --locked --target "$target" -p pixiu-ui --lib --crate-type staticlib)
host="$RUNNER_TEMP/PixiuHost"
python3 native/ios/stage.py "$host"
cp "native/target/$target/debug/libpixiu_ui.a" "$host/"
cd "$host"
# Mirror the upstream simulator CI. Crashlytics expects this key at build time.
# The host rejects dummy API keys at startup, so it never starts analytics.
plist=GoogleService-Info.plist
plutil -create xml1 "$plist"
for key in GOOGLE_APP_ID API_KEY PROJECT_ID GCM_SENDER_ID; do
  plutil -insert "$key" -string dummy "$plist"
done
plutil -insert BUNDLE_ID -string io.netbird.app "$plist"
plutil -insert IS_ANALYTICS_ENABLED -bool NO "$plist"
xcodebuild build -quiet -project NetBird.xcodeproj -scheme NetBird -configuration Debug \
 -destination 'generic/platform=iOS Simulator' -derivedDataPath "$RUNNER_TEMP/Derived" \
 ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO
ditto -c -k --keepParent "$RUNNER_TEMP/Derived/Build/Products/Debug-iphonesimulator/NetBird.app" "$GITHUB_WORKSPACE/Pixiu-simulator.zip"
