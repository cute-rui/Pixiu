#!/bin/bash
# Run the real simulator host past onboarding. Don't try to grant VPN privileges.
set -euo pipefail
app="$RUNNER_TEMP/Derived/Build/Products/Debug-iphonesimulator/NetBird.app"
bundle=$(plutil -extract CFBundleIdentifier raw "$app/Info.plist")
device=$(xcrun simctl list devices available --json | python3 -c '
import json,sys
devices=json.load(sys.stdin)["devices"]
print(next(d["udid"] for version in reversed(sorted(devices)) if ".iOS-" in version for d in devices[version] if "iPhone" in d["name"]))
')
xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" "$app"
log="$RUNNER_TEMP/pixiu-ios.log"
xcrun simctl launch --terminate-running-process --console "$device" "$bundle" -hasCompletedOnboarding YES >"$log" 2>&1 &
monitor=$!
trap 'xcrun simctl terminate "$device" "$bundle" || true' EXIT
for _ in {1..40}; do
    if grep -q 'Pixiu: Rust dashboard requested host state' "$log"; then
        sleep 3
        kill -0 "$monitor"
        xcrun simctl io "$device" screenshot native-ios.png
        exit 0
    fi
    kill -0 "$monitor" || break
    sleep 2
done
xcrun simctl io "$device" screenshot native-ios.png || true
tail -60 "$log"
exit 1
