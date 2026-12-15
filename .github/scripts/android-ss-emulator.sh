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
adb shell svc wifi enable >/dev/null || true
adb logcat -G 16M >/dev/null || true
echo "guest routes:"
adb shell ip route || true
ready=0
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
  if adb shell "toybox nc -z -w 3 1.1.1.1 443"; then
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
