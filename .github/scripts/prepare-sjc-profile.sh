#!/usr/bin/env bash
# Writes the device login file and the Mihomo profile under RUNNER_TEMP.
# Does not print the management address, setup key, private key, or proxy secret.
set -euo pipefail
umask 077

if [ "${PIXIU_RUNNER_EXIT:-0}" = 1 ]; then
  NB_SS_PASSWORD=$(openssl rand -hex 32)
fi
if [ -z "${NB_SETUP_KEY:-}" ] || [ -z "${NB_MGMT_URL:-}" ] || [ -z "${NB_SS_PASSWORD:-}" ]; then
  echo "missing management or exit credentials" >&2
  exit 1
fi

root=$(cd "$(dirname "$0")/../.." && pwd)
material="${RUNNER_TEMP}/peer-material"
(
  cd "$root/netbird"
  NB_MATERIAL_OUT="$material" go run ./ci/peercheck
)
addr=$(awk -F= '/^addr=/{print substr($0,6)}' "$material")
if [ -z "$addr" ]; then
  echo "sjc address was not found" >&2
  exit 1
fi

probe=$(getent ahostsv4 httpbin.org | awk 'NR==1 {print $1}')
if [ -z "$probe" ]; then
  echo "probe address was not found" >&2
  exit 1
fi

{
  printf 'url=%s\n' "$NB_MGMT_URL"
  awk -F= '/^key=/{print}' "$material"
  printf 'addr=%s\n' "$addr"
} > "${RUNNER_TEMP}/device-material"

server="$addr"
cipher=rc4-md5
if [ "${PIXIU_RUNNER_EXIT:-0}" = 1 ]; then
  server=127.0.0.1
  cipher=aes-128-gcm
  cat > "$RUNNER_TEMP/runner-ss.yaml" <<EOF
listeners:
  - name: fixture
    type: shadowsocks
    listen: 127.0.0.1
    port: 8388
    cipher: $cipher
    password: "$NB_SS_PASSWORD"
rules:
  - MATCH,DIRECT
EOF
fi

(
  cd "$root/bridge"
  NB_SJC_ADDR="$server" \
  NB_SS_PORT=8388 \
  NB_SS_CIPHER="$cipher" \
  NB_SS_PASSWORD="$NB_SS_PASSWORD" \
  NB_PROBE_IP="$probe" \
  NB_PROFILE_OUT="${RUNNER_TEMP}/sjc-profile.yaml" \
  go run ./ci/writeprofile
)
echo "profile ready"
