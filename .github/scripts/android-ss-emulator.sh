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
# gomobile forces cgo, so the dial uses Android's resolver. The slirp lease
# often has an address and no nameserver, and the lookup then burns the
# whole 30s dial deadline. /etc is read-only on this image.
ids=$(adb shell dumpsys connectivity | tr -d '\r' | grep -oE 'network\{[0-9]+\}' | grep -oE '[0-9]+' | sort -u || true)
if [ -z "$ids" ]; then
  ids="0 100 101"
fi
for id in $ids; do
  adb shell ndc resolver setnetdns "$id" localdomain 8.8.8.8 8.8.4.4 || true
done
lookup=$(adb shell ping -c 1 -W 5 dns.google | tr -d '\r' || true)
printf '%s\n' "$lookup" | head -2
printf '%s\n' "$lookup" | grep -q 'PING ' || {
  echo "guest resolver is not answering"
  exit 1
}
echo "guest resolver ready"
# Confirm the management host itself, without printing it. The dial uses that
# host and the scheme's default port when the URL omits one.
mgmt_ep=$(python3 - <<'PY'
import os, re, urllib.parse
path = os.environ["RUNNER_TEMP"] + "/device-material"
url = ""
for line in open(path):
    if line.startswith("url="):
        url = line[4:].strip()
        break
u = urllib.parse.urlparse(url)
host = u.hostname or ""
port = u.port or (443 if u.scheme == "https" else 80)
if not re.fullmatch(r"[A-Za-z0-9.-]+", host) or not (1 <= port <= 65535):
    raise SystemExit(2)
print(f"{host} {port}")
PY
) || { echo "management endpoint unreadable"; exit 1; }
mgmt_host=${mgmt_ep%% *}
mgmt_port=${mgmt_ep##* }
if adb shell "toybox nc -w 8 ${mgmt_host} ${mgmt_port} </dev/null" >/dev/null 2>&1; then
  echo "management tcp ready"
else
  echo "management tcp failed"
fi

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
