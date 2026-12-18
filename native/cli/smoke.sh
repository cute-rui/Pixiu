#!/bin/bash
# Run only on an isolated Actions runner. Exercise the stock core via loopback.
set -euo pipefail
export XDG_CONFIG_HOME="$RUNNER_TEMP/cli-smoke"
mkdir -p "$XDG_CONFIG_HOME"
export PATH="$RUNNER_TEMP/pixiu-distribution/package/Pixiu:$PATH"
pixiu init --yes
pixiu apply 2>"$RUNNER_TEMP/daemon-down"
grep -q 'netbird daemon is not running' "$RUNNER_TEMP/daemon-down"
grep -q 'MATCH,DIRECT' "$XDG_CONFIG_HOME/pixiu-native/config.yaml"
# A guarded start must stop before it launches Mihomo.
mkdir -p "$RUNNER_TEMP/wifi"
printf '#!/bin/sh\necho yes:Guest\n' > "$RUNNER_TEMP/wifi/nmcli"
chmod +x "$RUNNER_TEMP/wifi/nmcli"
sed -i 's/^wifi_blacklist = .*/wifi_blacklist = ["Guest"]/' "$XDG_CONFIG_HOME/pixiu.toml"
if PATH="$RUNNER_TEMP/wifi:$PATH" pixiu start; then pixiu stop; exit 1; fi
pixiu status | grep -q stopped
usage=$(pixiu resources)
grep -Eq '^System CPU +[<0-9.]+%' <<<"$usage"
grep -Eq '^System RAM +[0-9.]+ / [0-9.]+ GiB' <<<"$usage"
if grep -q Mihomo <<<"$usage"; then exit 1; fi
sed -i 's/^wifi_blacklist = .*/wifi_blacklist = []/' "$XDG_CONFIG_HOME/pixiu.toml"
echo 'enable: false' | pixiu section tun --set
echo 'test' | pixiu add ss West 127.0.0.1:20101 --user aes-128-gcm
echo '' | pixiu add s5 Local 127.0.0.1:20102
echo '' | pixiu add http East 127.0.0.1:20103
pixiu nodes | grep -q socks5
pixiu save baseline
pixiu profiles | grep -q baseline
if pixiu save baseline; then exit 1; fi
trap 'pixiu stop' EXIT
echo "Check process identity, live controls and reload"
pixiu start
pixiu status | grep -q running
usage=$(pixiu resources)
grep -Eq '^Mihomo CPU +[<0-9.]+%' <<<"$usage"
grep -Eq '^Mihomo RAM +[0-9.]+ MiB' <<<"$usage"
pixiu select Pixiu Local
pixiu connections | grep -q downloadTotal
pixiu inspect version | grep -q 1.19.32
pixiu resolver 9.9.9.9
pixiu section dns | grep -q '9.9.9.9'
pixiu rule example.org reject
pixiu section rules | grep -q 'DOMAIN-SUFFIX,example.org,REJECT'
pixiu flush-dns
pixiu remove-node East
if pixiu nodes | grep -q East; then exit 1; fi
pixiu restore baseline
python3 cli/traffic.py
echo 'direct' | pixiu section mode --set
pixiu section mode | grep -q direct
pixiu restore baseline
pixiu section mode | grep -q rule
echo "Check graceful exit"
pixiu stop
pixiu status | grep -q stopped
for i in {1..8}; do
    echo "Start/stop cycle $i"
    pixiu start
    pixiu status | grep -q running
    pixiu stop
    pixiu status | grep -q stopped
done
trap - EXIT
# The Rust CLI must forward upstream arguments and exit status unchanged.
pixiu nb version | grep '0.85.1'
pixiu nb networks --help > "$RUNNER_TEMP/networks-help"
grep -q 'deselect' "$RUNNER_TEMP/networks-help"
if pixiu nb invalid-subcommand; then exit 1; fi
