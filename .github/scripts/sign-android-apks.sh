#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
#
# Android's installer reports "the package contains no certificates" unless
# AndroidManifest.xml carries a JAR certificate it can read: v1 files in
# META-INF must be stored (not deflated), no entry may use a ZIP data
# descriptor, and v2/v3 must be the block apksigner itself writes. Do not
# sign with jarsigner or a hand-built signing block; both have shipped
# packages the installer rejected.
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

tools_dir=$(cd "$(dirname "${apksigner}")" && pwd)
zipalign="${ZIPALIGN:-${tools_dir}/zipalign}"
jarsigner="${JARSIGNER:-jarsigner}"

if [ ! -x "${zipalign}" ]; then
  echo "zipalign not found next to apksigner" >&2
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

# The system installer collects certificates from AndroidManifest.xml. It
# reports that the package has none when a v1 file is deflated, when any
# entry has a data descriptor, or when the v2 block was not written by
# apksigner. This rejects those packages before they are published.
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
  strip_jar_signature "${apk}" "${work}/stripped.apk"
  "${zipalign}" -f -p 4 "${work}/stripped.apk" "${work}/aligned.apk"
  "${apksigner}" sign \
    --ks "${ANDROID_KEYSTORE_FILE}" \
    --ks-key-alias "${ANDROID_KEY_ALIAS}" \
    --ks-pass env:ANDROID_KEYSTORE_PASSWORD \
    --key-pass env:ANDROID_KEY_PASSWORD \
    --v1-signing-enabled true \
    --v2-signing-enabled true \
    --v3-signing-enabled true \
    --v4-signing-enabled false \
    --out "${work}/signed.apk" \
    "${work}/aligned.apk"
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
