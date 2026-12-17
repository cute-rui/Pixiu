#!/bin/bash
# Run only on an isolated Actions runner. Exercise the stock core via loopback.
set -euo pipefail
export XDG_CONFIG_HOME="$RUNNER_TEMP/cli-smoke"
mkdir -p "$XDG_CONFIG_HOME"
export PATH="$PWD/target/debug:$RUNNER_TEMP:$PATH"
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
trap 'pixiu stop' EXIT
pixiu start
pixiu status | grep -q running
pixiu select Pixiu Local
pixiu connections | grep -q downloadTotal
echo 'direct' | pixiu section mode --set
pixiu section mode | grep -q direct
pixiu stop
pixiu status | grep -q stopped
