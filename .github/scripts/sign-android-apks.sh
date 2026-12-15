#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
#
# Android's installer reports "the package contains no certificates" unless
# the JAR certificate is stored, MANIFEST.MF is the first ZIP entry, no entry
# uses a data descriptor, and a v2 block sits on a 4096-byte boundary.
# apksigner deflates META-INF/*.SF, and with v1 disabled it drops the JAR
# certificate entirely. jarsigner writes the stored v1 files. The v2 and v3
# blocks are inserted afterwards without rewriting those entries.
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

# jarsigner sets the ZIP data-descriptor flag. Android then reports that the
# package has no certificate. Strip the descriptors here and let the following
# zipalign restore entry alignment. JAR digests cover entry contents, not headers.
clear_data_descriptors() {
  python3 - "$1" "$2" <<'PY'
import struct
import sys

src, dst = sys.argv[1], sys.argv[2]
data = open(src, "rb").read()


def u16(buf, off):
    return struct.unpack_from("<H", buf, off)[0]


def u32(buf, off):
    return struct.unpack_from("<I", buf, off)[0]


def find_eocd(buf):
    start = max(0, len(buf) - 22 - 65535)
    for off in range(len(buf) - 22, start - 1, -1):
        if buf[off:off + 4] == b"PK\x05\x06":
            comment = u16(buf, off + 20)
            if off + 22 + comment == len(buf):
                return off
    raise SystemExit("APK has no end of central directory")


eocd = find_eocd(data)
cd_off = u32(data, eocd + 16)
cd_size = u32(data, eocd + 12)
count = u16(data, eocd + 10)
if cd_off + cd_size != eocd:
    raise SystemExit("descriptors must be cleared before the signing block is added")
comment = data[eocd + 22:]

recs = []
pos = cd_off
for _ in range(count):
    if data[pos:pos + 4] != b"PK\x01\x02":
        raise SystemExit("bad central directory")
    name_len = u16(data, pos + 28)
    extra_len = u16(data, pos + 30)
    comment_len = u16(data, pos + 32)
    body = pos + 46
    recs.append({
        "ver_made": u16(data, pos + 4),
        "ver_need": u16(data, pos + 6),
        "flag": u16(data, pos + 8),
        "method": u16(data, pos + 10),
        "time": u16(data, pos + 12),
        "date": u16(data, pos + 14),
        "crc": u32(data, pos + 16),
        "comp": u32(data, pos + 20),
        "uncomp": u32(data, pos + 24),
        "disk": u16(data, pos + 34),
        "iattr": u16(data, pos + 36),
        "eattr": u32(data, pos + 38),
        "lfh": u32(data, pos + 42),
        "name": data[body:body + name_len],
        "cd_extra": data[body + name_len:body + name_len + extra_len],
        "cmt": data[body + name_len + extra_len:body + name_len + extra_len + comment_len],
    })
    pos += 46 + name_len + extra_len + comment_len
if pos != eocd:
    raise SystemExit("central directory does not end at the EOCD")

out = bytearray()
for rec in sorted(recs, key=lambda rec: rec["lfh"]):
    lfh = rec["lfh"]
    if data[lfh:lfh + 4] != b"PK\x03\x04":
        raise SystemExit("bad local header")
    name_len = u16(data, lfh + 26)
    extra_len = u16(data, lfh + 28)
    local_name = data[lfh + 30:lfh + 30 + name_len]
    local_extra = data[lfh + 30 + name_len:lfh + 30 + name_len + extra_len]
    if local_name != rec["name"]:
        raise SystemExit("local and central entry names differ")
    data_off = lfh + 30 + name_len + extra_len
    end = data_off + rec["comp"]
    if end > len(data):
        raise SystemExit("entry extends past the archive")
    blob = data[data_off:end]
    flag = u16(data, lfh + 6) & ~8
    header = struct.pack(
        "<IHHHHHIIIHH",
        0x04034B50,
        u16(data, lfh + 4),
        flag,
        u16(data, lfh + 8),
        u16(data, lfh + 10),
        u16(data, lfh + 12),
        rec["crc"],
        rec["comp"],
        rec["uncomp"],
        len(local_name),
        len(local_extra),
    )
    rec["new_lfh"] = len(out)
    rec["out_flag"] = flag
    out += header + local_name + local_extra + blob

cd = bytearray()
for rec in recs:
    name = rec["name"]
    extra = rec["cd_extra"]
    entry_comment = rec["cmt"]
    cd += struct.pack(
        "<IHHHHHHIIIHHHHHII",
        0x02014B50,
        rec["ver_made"],
        rec["ver_need"],
        rec["out_flag"],
        rec["method"],
        rec["time"],
        rec["date"],
        rec["crc"],
        rec["comp"],
        rec["uncomp"],
        len(name),
        len(extra),
        len(entry_comment),
        rec["disk"],
        rec["iattr"],
        rec["eattr"],
        rec["new_lfh"],
    )
    cd += name + extra + entry_comment

cd_off_out = len(out)
eocd_out = bytearray(data[eocd:eocd + 22])
struct.pack_into("<I", eocd_out, 12, len(cd))
struct.pack_into("<I", eocd_out, 16, cd_off_out)
open(dst, "wb").write(out + cd + eocd_out + comment)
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
  "${jarsigner}" \
    -sigalg SHA256withRSA \
    -digestalg SHA-256 \
    -keystore "${ANDROID_KEYSTORE_FILE}" \
    -storepass:env ANDROID_KEYSTORE_PASSWORD \
    -keypass:env ANDROID_KEY_PASSWORD \
    -signedjar "${work}/v1.apk" \
    "${work}/aligned.apk" \
    "${ANDROID_KEY_ALIAS}"
  clear_data_descriptors "${work}/v1.apk" "${work}/v1clean.apk"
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
