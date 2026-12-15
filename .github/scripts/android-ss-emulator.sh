#!/usr/bin/env bash
# Installs the already-built debug APKs and runs the sjc exit test.
# The login file and the profile are copied into the app sandbox and not printed.
set -euo pipefail

pkg="${NETBIRD_APPLICATION_ID:-io.netbird.client}"
files="/data/data/${pkg}/files"
apk_dir="android-client/app/build/outputs/apk"

adb wait-for-device
adb install -r -t -g "${apk_dir}/debug/app-debug.apk"
adb install -r -t "${apk_dir}/androidTest/debug/app-debug-androidTest.apk"

# The app creates the files, so they keep the app data SELinux type.
# A root copy into /data/data is denied to the process that later reads them.
install_private() {
  local src="$1" name="$2"
  adb push "$src" "/data/local/tmp/${name}" >/dev/null
  adb shell "base64 '/data/local/tmp/${name}' | run-as '${pkg}' sh -c 'mkdir -p files && base64 -d > files/${name} && chmod 600 files/${name}'"
  adb shell rm -f "/data/local/tmp/${name}"
}
install_private "${RUNNER_TEMP}/device-material" pixiu-material
install_private "${RUNNER_TEMP}/sjc-profile.yaml" pixiu-profile

out="${RUNNER_TEMP}/instrument.txt"
adb shell am instrument -w -r \
  -e class io.netbird.client.e2e.SjcExitTest \
  -e material "${files}/pixiu-material" \
  -e profile "${files}/pixiu-profile" \
  "${pkg}.test/androidx.test.runner.AndroidJUnitRunner" | tee "$out"

grep -q 'probe-before=absent' "$out"
grep -q 'vpn=pixiu-ci' "$out"
grep -q 'node=sjc' "$out"
grep -q 'probe-after=present token=' "$out"
grep -q 'INSTRUMENTATION_CODE: 0' "$out"
