#!/bin/bash
set -eu
# Add a single Go file to a scratch copy, leaving the checkout untouched.
dest="$RUNNER_TEMP/pixiu-sdk"
mkdir -p "$dest/android-client/gomobile"
cp -R netbird bridge "$dest/"
cp native/mobile/control.go "$dest/netbird/client/android/pixiu_control.go"
ln -s ../netbird "$dest/android-client/netbird"
(cd "$dest/android-client" && bash "$GITHUB_WORKSPACE/android-client/build-android-lib.sh" "${GITHUB_SHA:0:7}")
cp "$dest/android-client/gomobile/netbird.aar" android-client/gomobile/
