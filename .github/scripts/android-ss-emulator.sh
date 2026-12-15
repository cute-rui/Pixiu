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

adb root
adb wait-for-device

owner=$(adb shell stat -c '%u:%g' "/data/data/${pkg}" | tr -d '\r')
adb shell mkdir -p "$files"
adb push "${RUNNER_TEMP}/device-material" /data/local/tmp/pixiu-material >/dev/null
adb push "${RUNNER_TEMP}/sjc-profile.yaml" /data/local/tmp/pixiu-profile >/dev/null
adb shell "cp /data/local/tmp/pixiu-material ${files}/pixiu-material && cp /data/local/tmp/pixiu-profile ${files}/pixiu-profile && chown ${owner} ${files}/pixiu-material ${files}/pixiu-profile && chmod 600 ${files}/pixiu-material ${files}/pixiu-profile && rm -f /data/local/tmp/pixiu-material /data/local/tmp/pixiu-profile"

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
