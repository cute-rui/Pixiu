#!/bin/bash
# Run only on an isolated Actions runner. Exercise the stock core via loopback.
set -euo pipefail
export XDG_CONFIG_HOME="$RUNNER_TEMP/cli-smoke"
mkdir -p "$XDG_CONFIG_HOME"
export PATH="$PWD/target/release:$RUNNER_TEMP:$PATH"
curl --retry 3 -fLsS https://github.com/MetaCubeX/mihomo/releases/download/v1.19.32/mihomo-linux-amd64-v1-v1.19.32.gz -o "$RUNNER_TEMP/mihomo.gz"
echo "306f81e723e60ce6b828899a6fe83e1d00e9ecefb2dc8d4d849312a5bc00efdc  $RUNNER_TEMP/mihomo.gz" | sha256sum -c -
gzip -dc "$RUNNER_TEMP/mihomo.gz" > "$RUNNER_TEMP/mihomo"
chmod +x "$RUNNER_TEMP/mihomo"
pixiu init --yes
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
pixiu select Pixiu Local
pixiu connections | grep -q downloadTotal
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
curl --retry 3 -fLsS https://github.com/netbirdio/netbird/releases/download/v0.85.1/netbird_0.85.1_linux_amd64.tar.gz -o "$RUNNER_TEMP/netbird.tar.gz"
echo "968da59cf5b510f9a87f571d5e74ec191d1df768476dd256429fdbf99a62df0c  $RUNNER_TEMP/netbird.tar.gz" | sha256sum -c -
tar -xzf "$RUNNER_TEMP/netbird.tar.gz" -C "$RUNNER_TEMP" netbird
pixiu nb version | grep '0.85.1'
pixiu nb networks --help > "$RUNNER_TEMP/networks-help"
grep -q 'deselect' "$RUNNER_TEMP/networks-help"
if pixiu nb invalid-subcommand; then exit 1; fi
