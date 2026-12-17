#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
#
# Keep the v1 signature files uncompressed, then add v2 and v3 without
# changing the aligned ZIP entries.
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
java_bin="${JAVA:-java}"
javac_bin="${JAVAC:-javac}"
jarsigner="${JARSIGNER:-}"
if [ -z "${jarsigner}" ] && [ -n "${JAVA_HOME:-}" ]; then
  jarsigner="${JAVA_HOME}/bin/jarsigner"
fi
if [ -z "${jarsigner}" ]; then
  jarsigner=$(command -v jarsigner || true)
fi

if [ ! -x "${zipalign}" ] || [ ! -x "${aapt}" ] || [ ! -f "${apksigner_jar}" ]; then
  echo "zipalign, aapt, or apksigner.jar not found next to apksigner" >&2
  exit 1
fi
if [ -z "${jarsigner}" ] || [ ! -x "${jarsigner}" ]; then
  echo "jarsigner not found" >&2
  exit 1
fi

want=(arm64-v8a armeabi-v7a x86_64 x86)
if [[ "${2:-}" == --nsh ]]; then
  want=(arm64-v8a x86_64)
fi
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

# A seekable output lets zipfile write sizes into local headers without
# data descriptors. JAR digests cover the contents, so storing jarsigner's
# compressed signature entries before zipalign preserves v1 verification.
rewrite_jar() {
  python3 - "$1" "$2" "$3" <<'PY'
import sys
import zipfile

src, dst, mode = sys.argv[1:]
with zipfile.ZipFile(src) as zin, zipfile.ZipFile(dst, "w") as zout:
    for info in zin.infolist():
        name = info.filename.upper()
        signature = name == "META-INF/MANIFEST.MF" or (
            name.startswith("META-INF/") and name.count("/") == 1
            and name.endswith((".SF", ".RSA", ".DSA", ".EC"))
        )
        if signature and mode == "strip":
            continue
        data = zin.read(info)
        info.extra = b""  # zipalign will regenerate padding
        if signature:
            info.compress_type = zipfile.ZIP_STORED
        zout.writestr(info, data)
PY
}

assert_installer_can_see_certificate() {
  python3 - "$1" <<'PY'
import struct
import sys

path = sys.argv[1]
data = open(path, "rb").read()


def u16(off):
    return struct.unpack_from("<H", data, off)[0]


def u32(off):
    return struct.unpack_from("<I", data, off)[0]


start = max(0, len(data) - 22 - 65535)
eocd = None
for off in range(len(data) - 22, start - 1, -1):
    if data[off:off + 4] == b"PK\x05\x06" and off + 22 + u16(off + 20) == len(data):
        eocd = off
        break
if eocd is None:
    sys.exit("no end of central directory")
cd_off = u32(eocd + 16)
cd_size = u32(eocd + 12)
count = u16(eocd + 10)
if data[cd_off - 16:cd_off] != b"APK Sig Block 42":
    sys.exit("signing block magic is not in front of the central directory")
pos = cd_off
end = cd_off + cd_size
saw_manifest = False
saw_block = False
while pos + 46 <= end and count:
    if data[pos:pos + 4] != b"PK\x01\x02":
        sys.exit("bad central directory")
    flag = u16(pos + 8)
    method = u16(pos + 10)
    name_len = u16(pos + 28)
    extra_len = u16(pos + 30)
    comment_len = u16(pos + 32)
    name = data[pos + 46:pos + 46 + name_len].decode("utf-8", "replace")
    if flag & 8:
        sys.exit("data descriptor flag remains on " + name)
    upper = name.upper()
    signature = upper == "META-INF/MANIFEST.MF" or (
        upper.startswith("META-INF/")
        and upper.count("/") == 1
        and upper.endswith((".SF", ".RSA", ".DSA", ".EC"))
    )
    if signature and method != 0:
        sys.exit("signature entry is compressed: " + name)
    if upper == "META-INF/MANIFEST.MF":
        saw_manifest = True
    if upper.endswith((".RSA", ".DSA", ".EC")) and upper.startswith("META-INF/"):
        saw_block = True
    pos += 46 + name_len + extra_len + comment_len
    count -= 1
if not saw_manifest or not saw_block:
    sys.exit("JAR certificate files are missing")
PY
}

for abi in "${want[@]}"; do
  apk="${dest}/pixiu-android-${abi}.apk"
  work=$(mktemp -d)
  rewrite_jar "${apk}" "${work}/stripped.apk" strip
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
  rewrite_jar "${work}/v1.apk" "${work}/v1clean.apk" store
  "${zipalign}" -f -p 4 "${work}/v1clean.apk" "${work}/v1aligned.apk"
  min_sdk=$("${aapt}" dump badging "${work}/v1clean.apk" | sed -n "s/.*sdkVersion:'\\([0-9][0-9]*\\)'.*/\\1/p" | head -n 1)
  if [ -z "${min_sdk}" ]; then
    echo "could not read minSdk from $(basename "${apk}")" >&2
    exit 1
  fi
  # Do not run apksigner sign here. It either deflates META-INF/*.SF or, with
  # v1 disabled, deletes the JAR certificate while rewriting the archive.
  "${java_bin}" -cp "${classes}:${apksigner_jar}" AddApkSigningBlock \
    "${work}/v1aligned.apk" \
    "${work}/signed.apk" \
    "${ANDROID_KEYSTORE_FILE}" \
    "${ANDROID_KEY_ALIAS}" \
    "${min_sdk}"
  if ! assert_installer_can_see_certificate "${work}/signed.apk"; then
    echo "$(basename "${apk}") has no certificate the installer can read" >&2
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
    echo "$(basename "${apk}") JAR certificate is not visible" >&2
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
