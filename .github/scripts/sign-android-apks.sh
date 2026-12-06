#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
#
# apksigner writes META-INF/MANIFEST.MF at the end of the archive. Android
# installers that read the JAR certificate through JarInputStream then report
# that the package contains no certificate, even when v2 and v3 verify.
# jarsigner puts the manifest first. v2 and v3 are inserted afterwards without
# moving ZIP entries, so that certificate stays visible.
set -euo pipefail

dest="${1:?apk directory is required}"
script_dir=$(cd "$(dirname "$0")" && pwd)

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

tools_dir=$(cd "$(dirname "${apksigner}")" && pwd)
zipalign="${ZIPALIGN:-${tools_dir}/zipalign}"
aapt="${AAPT:-${tools_dir}/aapt}"
apksigner_jar="${APKSIGNER_JAR:-${tools_dir}/lib/apksigner.jar}"
jarsigner="${JARSIGNER:-jarsigner}"
java_bin="${JAVA:-java}"
javac_bin="${JAVAC:-javac}"

if [ ! -x "${zipalign}" ] || [ ! -x "${aapt}" ] || [ ! -f "${apksigner_jar}" ]; then
  echo "zipalign, aapt, or apksigner.jar not found next to apksigner" >&2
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

classes=$(mktemp -d)
trap 'rm -rf "${classes}"' EXIT
"${javac_bin}" --release 17 -cp "${apksigner_jar}" -d "${classes}" \
  "${script_dir}/AddApkSigningBlock.java"

require_scheme() {
  local certs="$1"
  local scheme="$2"
  local apk="$3"
  if ! printf '%s\n' "${certs}" | grep -qxF "${scheme}"; then
    echo "missing signature scheme on $(basename "${apk}"): ${scheme}" >&2
    exit 1
  fi
}

strip_jar_signature() {
  local src="$1"
  local dst="$2"
  python3 - "$src" "$dst" <<'PY'
import sys
import zipfile

src, dst = sys.argv[1], sys.argv[2]
suffixes = (".SF", ".RSA", ".DSA", ".EC")
with zipfile.ZipFile(src) as zin, zipfile.ZipFile(dst, "w") as zout:
    for info in zin.infolist():
        name = info.filename
        if name == "META-INF/MANIFEST.MF" or (
            name.startswith("META-INF/") and name.upper().endswith(suffixes)
        ):
            continue
        data = zin.read(name)
        new = zipfile.ZipInfo(filename=name, date_time=info.date_time)
        new.compress_type = info.compress_type
        new.external_attr = info.external_attr
        new.create_system = info.create_system
        zout.writestr(new, data)
PY
}

first_entry() {
  python3 - "$1" <<'PY'
import struct
import sys

data = open(sys.argv[1], "rb").read(200)
name_len = struct.unpack_from("<H", data, 26)[0]
sys.stdout.write(data[30:30 + name_len].decode())
PY
}

for abi in "${want[@]}"; do
  apk="${dest}/pixiu-android-${abi}.apk"
  work=$(mktemp -d)
  strip_jar_signature "${apk}" "${work}/stripped.apk"
  "${zipalign}" -f -p 4 "${work}/stripped.apk" "${work}/aligned.apk"
  "${jarsigner}" \
    -sigalg SHA256withRSA \
    -digestalg SHA-256 \
    -keystore "${ANDROID_KEYSTORE_FILE}" \
    -storepass:env ANDROID_KEYSTORE_PASSWORD \
    -keypass:env ANDROID_KEY_PASSWORD \
    -signedjar "${work}/v1.apk" \
    "${work}/aligned.apk" \
    "${ANDROID_KEY_ALIAS}"
  "${zipalign}" -f -p 4 "${work}/v1.apk" "${work}/v1aligned.apk"
  min_sdk=$("${aapt}" dump badging "${work}/v1aligned.apk" | sed -n "s/.*sdkVersion:'\\([0-9][0-9]*\\)'.*/\\1/p" | head -n 1)
  if [ -z "${min_sdk}" ]; then
    echo "could not read minSdk from $(basename "${apk}")" >&2
    exit 1
  fi
  "${java_bin}" -cp "${classes}:${apksigner_jar}" AddApkSigningBlock \
    "${work}/v1aligned.apk" \
    "${work}/signed.apk" \
    "${ANDROID_KEYSTORE_FILE}" \
    "${ANDROID_KEY_ALIAS}" \
    "${min_sdk}"
  if [ "$(first_entry "${work}/signed.apk")" != "META-INF/MANIFEST.MF" ]; then
    echo "$(basename "${apk}") does not start with META-INF/MANIFEST.MF" >&2
    exit 1
  fi
  if ! "${zipalign}" -c -p 4 "${work}/signed.apk"; then
    echo "$(basename "${apk}") is not zipaligned" >&2
    exit 1
  fi
  if ! jar_out=$("${jarsigner}" -verify "${work}/signed.apk" 2>&1); then
    echo "jarsigner rejected $(basename "${apk}")" >&2
    exit 1
  fi
  if ! printf '%s\n' "${jar_out}" | grep -q "jar verified"; then
    echo "jarsigner did not verify $(basename "${apk}")" >&2
    exit 1
  fi
  if printf '%s\n' "${jar_out}" | grep -q "Manifest is missing"; then
    echo "$(basename "${apk}") JAR certificate is not visible to JarInputStream" >&2
    exit 1
  fi
  if ! certs=$("${apksigner}" verify --min-sdk-version 21 --verbose --print-certs "${work}/signed.apk"); then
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
  cp "${work}/signed.apk" "${apk}"
  rm -rf "${work}"
done
