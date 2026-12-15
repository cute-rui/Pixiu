#!/usr/bin/env bash
# Runs SjcExitTest with Gradle connectedDebugAndroidTest, the same entry
# other Android projects use on android-emulator-runner. The emulator is
# already booted. Assets are not printed.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root/android-client"
chmod +x ./gradlew
adb wait-for-device
adb root >/dev/null || true
adb wait-for-device
adb shell settings put global private_dns_mode off >/dev/null || true
adb logcat -G 16M >/dev/null || true
# Phone AVDs sometimes learn 10.0.2.16 and never install the slirp gateway.
if ! adb shell ip route | tr -d '\r' | grep -q '^default'; then
  adb shell ip route add default via 10.0.2.2 dev eth0 \
    || adb shell ip route add default via 10.0.2.2 dev wlan0
fi
echo "guest routes:"
adb shell ip route
ready=0
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
  if adb shell "toybox nc -w 5 1.1.1.1 443 </dev/null"; then
    ready=1
    break
  fi
  sleep 2
done
if [ "$ready" != 1 ]; then
  echo "guest has no route to the internet"
  adb shell ip addr || true
  exit 1
fi
echo "guest network ready"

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
