#!/bin/bash
set -euo pipefail
app="$RUNNER_TEMP/Derived/Build/Products/Release-iphonesimulator/Pixiu.app"
bundle=$(plutil -extract CFBundleIdentifier raw "$app/Info.plist")
python3 native/ios/simulator.py "$app" "$bundle"
