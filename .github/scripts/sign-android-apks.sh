#!/usr/bin/env bash
# Sign each per-ABI release APK with the existing release keystore.
#
# apksigner writes META-INF/MANIFEST.MF at the end of the archive. Android
# installers that read the JAR certificate through JarInputStream then report
# that the package contains no certificate, even when v2 and v3 verify.
# jarsigner puts the manifest first. v2 and v3 are inserted afterwards without
# moving ZIP entries, so that certificate stays visible.
#
# jarsigner also sets the ZIP data-descriptor flag. Android's package parser
# cannot read those entries and reports that the package has no certificate.
# The descriptors are removed after signing, without moving entry bytes, and
# the v2 block is then placed on a 4096-byte boundary.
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

# jarsigner leaves a 16-byte data descriptor after entries whose general-purpose
# bit 3 is set. Later entries grow their local extra field by the number of
# descriptor bytes removed before them, so entry data stays at the same offset
# and zipalign still holds. JAR digests cover entry contents, not headers.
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


def pad_extra(extra, add):
    if add == 0:
        return extra
    if add < 4:
        raise SystemExit("alignment pad is too small")
    return extra + struct.pack("<HH", 0, add - 4) + bytes(add - 4)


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

order = sorted(recs, key=lambda rec: rec["lfh"])
for index, rec in enumerate(order):
    lfh = rec["lfh"]
    if data[lfh:lfh + 4] != b"PK\x03\x04":
        raise SystemExit("bad local header")
    name_len = u16(data, lfh + 26)
    extra_len = u16(data, lfh + 28)
    data_off = lfh + 30 + name_len + extra_len
    next_off = order[index + 1]["lfh"] if index + 1 < len(order) else cd_off
    tail = next_off - (data_off + rec["comp"])
    if tail < 0:
        raise SystemExit("zip entries overlap")
    if u16(data, lfh + 6) & 8 and tail >= 16 and data[data_off + rec["comp"]:data_off + rec["comp"] + 4] == b"PK\x07\x08":
        rec["desc"] = 16
    elif u16(data, lfh + 6) & 8 and tail >= 12 and data[data_off + rec["comp"]:data_off + rec["comp"] + 4] != b"PK\x03\x04":
        rec["desc"] = 12
    else:
        # zipalign sometimes leaves the data-descriptor flag set after the
        # descriptor bytes are already gone. Clearing the flag is enough.
        rec["desc"] = 0

out = bytearray()
cursor = 0
removed = 0
for rec in order:
    lfh = rec["lfh"]
    if lfh < cursor:
        raise SystemExit("zip entries overlap")
    if lfh > cursor:
        out += data[cursor:lfh]
    name_len = u16(data, lfh + 26)
    extra_len = u16(data, lfh + 28)
    local_name = data[lfh + 30:lfh + 30 + name_len]
    local_extra = data[lfh + 30 + name_len:lfh + 30 + name_len + extra_len]
    if local_name != rec["name"]:
        raise SystemExit("local and central entry names differ")
    data_off = lfh + 30 + name_len + extra_len
    blob = data[data_off:data_off + rec["comp"]]
    if (u32(data, lfh + 14) != rec["crc"] or u32(data, lfh + 18) != rec["comp"]
            or u32(data, lfh + 22) != rec["uncomp"]):
        raise SystemExit("local header sizes do not match the central directory")
    extra = pad_extra(local_extra, removed)
    if len(out) + 30 + len(local_name) + len(extra) != data_off:
        raise SystemExit(
            "entry data would move: " + local_name.decode("utf-8", "replace")
        )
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
        len(extra),
    )
    rec["new_lfh"] = len(out)
    out += header + local_name + extra + blob
    removed += rec["desc"]
    cursor = data_off + rec["comp"] + rec["desc"]
if cursor < cd_off:
    out += data[cursor:cd_off]
elif cursor > cd_off:
    raise SystemExit("entries run into the central directory")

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
        rec["flag"] & ~8,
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
  clear_data_descriptors "${work}/v1aligned.apk" "${work}/v1clean.apk"
  min_sdk=$("${aapt}" dump badging "${work}/v1clean.apk" | sed -n "s/.*sdkVersion:'\\([0-9][0-9]*\\)'.*/\\1/p" | head -n 1)
  if [ -z "${min_sdk}" ]; then
    echo "could not read minSdk from $(basename "${apk}")" >&2
    exit 1
  fi
  "${java_bin}" -cp "${classes}:${apksigner_jar}" AddApkSigningBlock \
    "${work}/v1clean.apk" \
    "${work}/signed.apk" \
    "${ANDROID_KEYSTORE_FILE}" \
    "${ANDROID_KEY_ALIAS}" \
    "${min_sdk}"
  if [ "$(first_entry "${work}/signed.apk")" != "META-INF/MANIFEST.MF" ]; then
    echo "$(basename "${apk}") does not start with META-INF/MANIFEST.MF" >&2
    exit 1
  fi
  if ! python3 - "${work}/signed.apk" <<'PY'
import struct
import sys

data = open(sys.argv[1], "rb").read()
start = max(0, len(data) - 22 - 65535)
eocd = None
for off in range(len(data) - 22, start - 1, -1):
    if data[off:off + 4] == b"PK\x05\x06":
        comment = struct.unpack_from("<H", data, off + 20)[0]
        if off + 22 + comment == len(data):
            eocd = off
            break
if eocd is None:
    sys.exit("no end of central directory")
cd_off = struct.unpack_from("<I", data, eocd + 16)[0]
if data[cd_off - 16:cd_off] != b"APK Sig Block 42":
    sys.exit("signing block magic is not in front of the central directory")
size = struct.unpack_from("<Q", data, cd_off - 24)[0]
block_start = cd_off - (size + 8)
if block_start % 4096 != 0 or (size + 8) % 4096 != 0:
    sys.exit(f"signing block is not page-aligned: start={block_start} size={size + 8}")
pos = cd_off
count = struct.unpack_from("<H", data, eocd + 10)[0]
for _ in range(count):
    if data[pos:pos + 4] != b"PK\x01\x02":
        sys.exit("bad central directory")
    flag = struct.unpack_from("<H", data, pos + 8)[0]
    if flag & 8:
        sys.exit("data descriptor flag remains")
    name_len = struct.unpack_from("<H", data, pos + 28)[0]
    extra_len = struct.unpack_from("<H", data, pos + 30)[0]
    comment_len = struct.unpack_from("<H", data, pos + 32)[0]
    pos += 46 + name_len + extra_len + comment_len
PY
  then
    echo "$(basename "${apk}") signing block or data descriptors are wrong" >&2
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
