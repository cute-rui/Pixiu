#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
# Gradle ABI splits can emit an APK that verifies as v2 only. jarsigner then
# reports the JAR unsigned, and Android reports that the package contains no
# certificate. This writes v1, v2, and v3 onto each split and checks them.
set -euo pipefail

dest="${1:?apk directory is required}"

for name in ANDROID_KEYSTORE_FILE ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_ALIAS ANDROID_KEY_PASSWORD; do
  if [ -z "${!name:-}" ]; then
    echo "missing ${name}" >&2
    exit 1
  fi
done

if [ ! -f "${ANDROID_KEYSTORE_FILE}" ]; then
  echo "keystore file not found" >&2
  exit 1
fi

apksigner="${APKSIGNER:-}"
if [ -z "${apksigner}" ] && [ -n "${ANDROID_HOME:-}" ]; then
  shopt -s nullglob
  candidates=("${ANDROID_HOME}"/build-tools/*/apksigner)
  if [ "${#candidates[@]}" -gt 0 ]; then
    apksigner=$(printf '%s\n' "${candidates[@]}" | sort -V | tail -1)
  fi
fi
if [ -z "${apksigner}" ] || [ ! -x "${apksigner}" ]; then
  echo "apksigner not found" >&2
  exit 1
fi

want=(arm64-v8a armeabi-v7a x86_64 x86)
shopt -s nullglob
found=("${dest}"/pixiu-android-*.apk)
if [ "${#found[@]}" -eq 0 ]; then
  echo "no pixiu android apks in ${dest}" >&2
  exit 1
fi

for apk in "${found[@]}"; do
  base=$(basename "${apk}")
  ok=0
  for abi in "${want[@]}"; do
    if [ "${base}" = "pixiu-android-${abi}.apk" ]; then
      ok=1
    fi
  done
  if [ "${ok}" -ne 1 ]; then
    echo "unexpected apk: ${base}" >&2
    exit 1
  fi
done

for abi in "${want[@]}"; do
  if [ ! -f "${dest}/pixiu-android-${abi}.apk" ]; then
    echo "missing ${abi} apk" >&2
    exit 1
  fi
done

require_scheme() {
  local certs="$1"
  local scheme="$2"
  local apk="$3"
  if ! printf '%s\n' "${certs}" | grep -qxF "${scheme}"; then
    echo "missing signature scheme on $(basename "${apk}"): ${scheme}" >&2
    exit 1
  fi
}

for abi in "${want[@]}"; do
  apk="${dest}/pixiu-android-${abi}.apk"
  "${apksigner}" sign \
    --ks "${ANDROID_KEYSTORE_FILE}" \
    --ks-pass env:ANDROID_KEYSTORE_PASSWORD \
    --ks-key-alias "${ANDROID_KEY_ALIAS}" \
    --key-pass env:ANDROID_KEY_PASSWORD \
    --v1-signing-enabled true \
    --v2-signing-enabled true \
    --v3-signing-enabled true \
    --v4-signing-enabled false \
    "${apk}"
  # The app minSdk is above 23, so a default verify ignores the JAR signature
  # and reports v1 as false even when META-INF contains a certificate. Checking
  # at API 21 requires that v1, v2, and v3 all verify.
  if ! certs=$("${apksigner}" verify --min-sdk-version 21 --verbose --print-certs "${apk}"); then
    echo "signature verification failed: $(basename "${apk}")" >&2
    exit 1
  fi
  printf '%s\n' "${certs}"
  require_scheme "${certs}" "Verified using v1 scheme (JAR signing): true" "${apk}"
  require_scheme "${certs}" "Verified using v2 scheme (APK Signature Scheme v2): true" "${apk}"
  require_scheme "${certs}" "Verified using v3 scheme (APK Signature Scheme v3): true" "${apk}"
  if printf '%s\n' "${certs}" | grep -q "CN=Android Debug"; then
    echo "$(basename "${apk}") is signed with the Android debug certificate." >&2
    exit 1
  fi
done
