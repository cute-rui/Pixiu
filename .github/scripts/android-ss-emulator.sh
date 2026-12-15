#!/usr/bin/env bash
# Runs SjcExitTest with Gradle connectedDebugAndroidTest, the same entry
# other Android projects use on android-emulator-runner. The emulator is
# already booted. Assets are not printed.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root/android-client"
chmod +x ./gradlew
adb wait-for-device
adb shell settings put global private_dns_mode off >/dev/null || true
adb logcat -G 16M >/dev/null || true
# The guest DNS proxy often never answers; 8.8.8.8 is set on the emulator
# command line. Fail here if the guest still has no network.
adb shell ping -c 1 -W 10 8.8.8.8
adb shell ping -c 1 -W 10 dns.google

set +e
./gradlew :app:connectedDebugAndroidTest --no-daemon \
  -Pandroid.testInstrumentationRunnerArguments.class=io.netbird.client.e2e.SjcExitTest
code=$?
set -e

adb logcat -d -s SjcExit:I NBVpnHarness:I EngineRunner:D EngineRunner:W EngineRunner:E \
  | sed -E 's#https?://[^ ]+#<url>#g' \
  | tee "${RUNNER_TEMP}/sjc-exit-logcat.txt"
if [ "$code" -ne 0 ]; then
  exit "$code"
fi
grep -q 'probe-before=absent' "${RUNNER_TEMP}/sjc-exit-logcat.txt"
grep -q 'vpn=pixiu-ci' "${RUNNER_TEMP}/sjc-exit-logcat.txt"
grep -q 'node=sjc' "${RUNNER_TEMP}/sjc-exit-logcat.txt"
grep -q 'probe-after=present token=' "${RUNNER_TEMP}/sjc-exit-logcat.txt"
