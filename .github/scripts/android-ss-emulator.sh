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
# DHCP often lands after boot. Retry the slirp gateway until the guest can
# open a TCP connection; a failed route add must not abort the wait.
ready=0
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
  if ! adb shell ip route | tr -d '\r' | grep -q '^default'; then
    adb shell ip route add default via 10.0.2.2 dev wlan0 >/dev/null 2>&1 \
      || adb shell ip route add default via 10.0.2.2 dev eth0 >/dev/null 2>&1 \
      || adb shell ip route add default via 10.0.2.2 dev radio0 >/dev/null 2>&1 \
      || true
  fi
  if adb shell "toybox nc -w 3 1.1.1.1 443 </dev/null" >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 2
done
echo "guest routes:"
adb shell ip route || true
if [ "$ready" != 1 ]; then
  echo "guest has no route to the internet"
  adb shell ip addr || true
  exit 1
fi
echo "guest network ready"
# The Android library is built with cgo off, so the dialer reads
# /etc/resolv.conf and otherwise sits on 127.0.0.1 until the deadline.
# /system is read-only until it is remounted.
write_resolv() {
  adb shell "printf 'nameserver 8.8.8.8\nnameserver 8.8.4.4\n' > /etc/resolv.conf" \
    && adb shell chmod 644 /etc/resolv.conf
}
adb remount || true
if ! write_resolv; then
  adb shell mount -o rw,remount / || true
  adb shell mount -o rw,remount /system || true
  write_resolv
fi
echo "guest resolv.conf:"
adb shell cat /etc/resolv.conf
ids=$(adb shell dumpsys connectivity | tr -d '\r' | grep -oE 'network\{[0-9]+\}' | grep -oE '[0-9]+' | sort -u || true)
for id in $ids; do
  adb shell ndc resolver setnetdns "$id" localdomain 8.8.8.8 8.8.4.4 || true
done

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
