#!/usr/bin/env bash
# Fixture tests for installer staging and the rolling prerelease publisher.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
stage="$root/.github/scripts/stage-installers.sh"
publish="$root/.github/scripts/publish-rolling-prerelease.sh"
fail=0

assert_ok() {
  if ! "$@"; then
    echo "FAIL: $*" >&2
    fail=1
  fi
}

assert_fail() {
  local status=0
  "$@" || status=$?
  if [ "$status" -eq 0 ]; then
    echo "FAIL: expected non-zero: $*" >&2
    fail=1
  fi
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/deb"
mkdir -p "$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/dmg"
mkdir -p "$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/nsis/nested"
mkdir -p "$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/ignore"
printf 'deb' >"$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/deb/Pixiu_2.6.0_amd64.deb"
printf 'dmg' >"$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/dmg/Pixiu_2.6.0_aarch64.dmg"
printf 'exe' >"$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/nsis/nested/Pixiu_2.6.0_x64-setup.exe"
printf 'nope' >"$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/ignore/notes.txt"
printf 'lib' >"$tmp/proj/target/x86_64-unknown-linux-gnu/release/bundle/nsis/helper.dll"

out="$tmp/out"
(
  cd "$tmp/proj"
  TARGET=x86_64-unknown-linux-gnu OUT="$out" bash "$stage"
)
assert_ok test -f "$out/Pixiu_2.6.0_amd64.deb"
assert_ok test -f "$out/Pixiu_2.6.0_aarch64.dmg"
assert_ok test -f "$out/Pixiu_2.6.0_x64-setup.exe"
assert_ok test ! -e "$out/notes.txt"
assert_ok test ! -e "$out/helper.dll"

assert_fail bash -c "cd '$tmp/proj' && TARGET=missing OUT='$tmp/missing-out' bash '$stage'"

mkdir -p "$tmp/empty-proj/target/t/release/bundle/empty"
assert_fail bash -c "cd '$tmp/empty-proj' && TARGET=t OUT='$tmp/empty-out' bash '$stage'"

stage_android="$root/.github/scripts/stage-android-apks.sh"
abi_src="$tmp/abi-src"
abi_out="$tmp/abi-out"
mkdir -p "$abi_src"
printf 'arm64' >"$abi_src/app-arm64-v8a-release.apk"
printf 'v7' >"$abi_src/app-armeabi-v7a-release.apk"
printf 'x64' >"$abi_src/app-x86_64-release.apk"
printf 'x86' >"$abi_src/app-x86-release.apk"
printf 'meta' >"$abi_src/output-metadata.json"
assert_ok bash "$stage_android" "$abi_src" "$abi_out"
assert_ok cmp "$abi_src/app-arm64-v8a-release.apk" "$abi_out/pixiu-android-arm64-v8a.apk"
assert_ok cmp "$abi_src/app-armeabi-v7a-release.apk" "$abi_out/pixiu-android-armeabi-v7a.apk"
assert_ok cmp "$abi_src/app-x86_64-release.apk" "$abi_out/pixiu-android-x86_64.apk"
assert_ok cmp "$abi_src/app-x86-release.apk" "$abi_out/pixiu-android-x86.apk"
assert_ok test ! -e "$abi_out/output-metadata.json"
assert_ok test ! -e "$abi_out/pixiu-android.apk"
assert_ok test ! -e "$abi_out/pixiu-android.aab"

mkdir -p "$tmp/universal-src"
cp -a "$abi_src/." "$tmp/universal-src/"
printf 'universal' >"$tmp/universal-src/app-universal-release.apk"
assert_fail bash "$stage_android" "$tmp/universal-src" "$tmp/universal-out"

mkdir -p "$tmp/unsigned-src"
cp -a "$abi_src/." "$tmp/unsigned-src/"
rm -f "$tmp/unsigned-src/app-arm64-v8a-release.apk"
printf 'unsigned' >"$tmp/unsigned-src/app-arm64-v8a-release-unsigned.apk"
assert_fail bash "$stage_android" "$tmp/unsigned-src" "$tmp/unsigned-out"

mkdir -p "$tmp/fat-src"
printf 'fat' >"$tmp/fat-src/app-release.apk"
assert_fail bash "$stage_android" "$tmp/fat-src" "$tmp/fat-out"

mkdir -p "$tmp/missing-abi-src"
cp -a "$abi_src/." "$tmp/missing-abi-src/"
rm -f "$tmp/missing-abi-src/app-x86_64-release.apk"
assert_fail bash "$stage_android" "$tmp/missing-abi-src" "$tmp/missing-abi-out"

bin="$tmp/bin"
mkdir -p "$bin"
cat >"$bin/gh" <<'EOF'
#!/bin/sh
printf '%s\0' "$@" >> "${GH_ARGS_NUL:?}"
case " $* " in
  *"targetCommitish"*)
    if [ "${FAKE_RELEASE_EXISTS:-0}" != "1" ]; then
      echo "release not found" >&2
      exit 1
    fi
    printf '%s\n' "${FAKE_RELEASE_SHA:-${FAKE_MAIN_SHA:?}}"
    exit 0
    ;;
  *" --json "*)
    printf 'https://github.com/cute-rui/Pixiu/releases/tag/prerelease\ttrue\tfalse\tfalse\t%s\n' "${FAKE_MAIN_SHA:?}"
    exit 0
    ;;
esac
if [ "$1" = "api" ]; then
  case " $* " in
    *"/commits/main"*)
      printf '%s\n' "${FAKE_MAIN_SHA:?}"
      exit 0
      ;;
    *"/compare/"*)
      printf '%s\n' "${FAKE_COMPARE_STATUS:-ahead}"
      exit 0
      ;;
    *"/releases/latest"*)
      if [ -n "${FAKE_LATEST_TAG:-}" ]; then
        printf '%s\n' "$FAKE_LATEST_TAG"
        exit 0
      fi
      echo "not found" >&2
      exit 1
      ;;
    *"/releases/tags/"*)
      printf 'https://github.com/cute-rui/Pixiu/releases/tag/prerelease\ttrue\tfalse\t%s\n' "${FAKE_MAIN_SHA:?}"
      exit 0
      ;;
  esac
  echo "unexpected api: $*" >&2
  exit 1
fi
if [ "$1" = "release" ] && [ "$2" = "view" ]; then
  if [ "${FAKE_RELEASE_EXISTS:-0}" = "1" ]; then
    exit 0
  fi
  echo "release not found" >&2
  exit 1
fi
if [ "$1" = "release" ] && [ "$2" = "delete" ]; then
  exit 0
fi
if [ "$1" = "release" ] && [ "$2" = "create" ]; then
  exit 0
fi
if [ "$1" = "release" ] && [ "$2" = "upload" ]; then
  exit 0
fi
if [ "$1" = "release" ] && [ "$2" = "edit" ]; then
  exit 0
fi
echo "unexpected gh invocation: $*" >&2
exit 1
EOF
chmod +x "$bin/gh"

has_arg() {
  local want="$1"
  local field
  while IFS= read -r -d '' field || [ -n "$field" ]; do
    if [ "$field" = "$want" ]; then
      return 0
    fi
  done <"$GH_ARGS_NUL"
  return 1
}

has_arg_suffix() {
  local want="$1"
  local field
  while IFS= read -r -d '' field || [ -n "$field" ]; do
    case "$field" in
      *"$want") return 0 ;;
    esac
  done <"$GH_ARGS_NUL"
  return 1
}

run_publish() {
  GH_ARGS_NUL="$tmp/gh-args"
  : >"$GH_ARGS_NUL"
  export GH_ARGS_NUL
  PATH="$bin:$PATH" \
    GITHUB_REPOSITORY="cute-rui/Pixiu" \
    GITHUB_SHA="abc123" \
    GITHUB_REF="refs/heads/main" \
    GITHUB_SERVER_URL="https://github.com" \
    FAKE_MAIN_SHA="${FAKE_MAIN_SHA:-abc123}" \
    FAKE_RELEASE_EXISTS="${FAKE_RELEASE_EXISTS:-0}" \
    FAKE_LATEST_TAG="${FAKE_LATEST_TAG:-}" \
    bash "$publish" "$1"
}

assets="$tmp/assets"
mkdir -p "$assets/pixiu-desktop-linux-amd64"
printf 'd' >"$assets/pixiu-desktop-linux-amd64/Pixiu_2.6.0_amd64.deb"
printf 'r' >"$assets/Pixiu-2.6.0-1.x86_64.rpm"
printf 'm' >"$assets/Pixiu_2.6.0_aarch64.dmg"
printf 'e' >"$assets/Pixiu_2.6.0_x64-setup.exe"
printf 'c' >"$assets/pixiu-linux-amd64"
printf 'w' >"$assets/pixiu-windows-amd64.exe"
printf 'a' >"$assets/pixiu-darwin-arm64"
printf 'k' >"$assets/pixiu-android-arm64-v8a.apk"
printf 'v' >"$assets/pixiu-android-armeabi-v7a.apk"
printf 'x' >"$assets/pixiu-android-x86_64.apk"
printf 'i' >"$assets/pixiu-android-x86.apk"

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=abc123 FAKE_MAIN_SHA=abc123 run_publish "$assets"
if has_arg "delete" || has_arg "create"; then
  echo "FAIL: same commit should attach, not replace" >&2
  fail=1
fi
assert_ok has_arg "upload"
assert_ok has_arg "--clobber"
assert_ok has_arg "edit"
assert_ok has_arg "Pixiu main prerelease abc123"
assert_ok has_arg_suffix "/Pixiu_2.6.0_amd64.deb"
assert_ok has_arg_suffix "/pixiu-android-arm64-v8a.apk"
assert_ok has_arg_suffix "/pixiu-android-armeabi-v7a.apk"
assert_ok has_arg_suffix "/pixiu-android-x86_64.apk"
assert_ok has_arg_suffix "/pixiu-android-x86.apk"

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=oldsha FAKE_MAIN_SHA=abc123 run_publish "$assets"
assert_ok has_arg "delete"
assert_ok has_arg "--cleanup-tag"
assert_ok has_arg "create"
assert_ok has_arg "--prerelease"
assert_ok has_arg "--latest=false"
assert_ok has_arg "--target"
assert_ok has_arg "abc123"
assert_ok has_arg "prerelease"
assert_ok has_arg "Pixiu main prerelease abc123"

FAKE_RELEASE_EXISTS=0 FAKE_MAIN_SHA=abc123 run_publish "$assets"
if has_arg "delete" || has_arg "upload"; then
  echo "FAIL: a new release should only be created" >&2
  fail=1
fi
assert_ok has_arg "create"
assert_ok has_arg "Pixiu main prerelease abc123"

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=newersha FAKE_COMPARE_STATUS=behind FAKE_MAIN_SHA=abc123 run_publish "$assets"
if has_arg "delete" || has_arg "upload" || has_arg "create"; then
  echo "FAIL: an older build appended to a newer prerelease" >&2
  fail=1
fi

FAKE_MAIN_SHA=newer run_publish "$assets"
if has_arg "delete" || has_arg "create"; then
  echo "FAIL: stale main mutated the release" >&2
  fail=1
fi

GH_ARGS_NUL="$tmp/gh-other"
: >"$GH_ARGS_NUL"
export GH_ARGS_NUL
PATH="$bin:$PATH" \
  GITHUB_REPOSITORY="cute-rui/Pixiu" \
  GITHUB_SHA="abc123" \
  GITHUB_REF="refs/heads/other" \
  FAKE_MAIN_SHA="abc123" \
  bash "$publish" "$assets"
if [ -s "$GH_ARGS_NUL" ]; then
  echo "FAIL: non-main ref invoked gh" >&2
  fail=1
fi

set +e
FAKE_LATEST_TAG=prerelease FAKE_RELEASE_EXISTS=1 FAKE_MAIN_SHA=abc123 run_publish "$assets"
marked_latest=$?
set -e
if [ "$marked_latest" -eq 0 ]; then
  echo "FAIL: a release marked Latest should fail" >&2
  fail=1
fi

fat_assets="$tmp/fat-assets"
cp -a "$assets/." "$fat_assets/"
printf 'fat' >"$fat_assets/pixiu-android.apk"
set +e
FAKE_RELEASE_EXISTS=1 FAKE_MAIN_SHA=abc123 run_publish "$fat_assets"
universal=$?
set -e
if [ "$universal" -eq 0 ]; then
  echo "FAIL: a universal apk should fail" >&2
  fail=1
fi
if has_arg "delete"; then
  echo "FAIL: a universal apk deleted the release" >&2
  fail=1
fi

android_only="$tmp/android-only"
mkdir -p "$android_only"
printf 'k' >"$android_only/pixiu-android-arm64-v8a.apk"
printf 'v' >"$android_only/pixiu-android-armeabi-v7a.apk"
printf 'x' >"$android_only/pixiu-android-x86_64.apk"
printf 'i' >"$android_only/pixiu-android-x86.apk"
FAKE_RELEASE_EXISTS=0 FAKE_MAIN_SHA=abc123 run_publish "$android_only"
if has_arg "delete" || has_arg "upload"; then
  echo "FAIL: the first finished build should open the prerelease" >&2
  fail=1
fi
assert_ok has_arg "create"
assert_ok has_arg_suffix "/pixiu-android-arm64-v8a.apk"

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=abc123 FAKE_MAIN_SHA=abc123 run_publish "$android_only"
if has_arg "delete" || has_arg "create"; then
  echo "FAIL: a later build should only attach" >&2
  fail=1
fi
assert_ok has_arg "upload"

dup="$tmp/dup"
mkdir -p "$dup/a" "$dup/b"
printf '1' >"$dup/a/same.deb"
printf '2' >"$dup/b/same.deb"
set +e
FAKE_MAIN_SHA=abc123 run_publish "$dup"
duplicate=$?
set -e
if [ "$duplicate" -eq 0 ]; then
  echo "FAIL: duplicate asset names should fail" >&2
  fail=1
fi
if has_arg "delete"; then
  echo "FAIL: duplicate asset names deleted the release" >&2
  fail=1
fi

sign_android="$root/.github/scripts/sign-android-apks.sh"
sign_dir="$tmp/sign-apks"
mkdir -p "$sign_dir"
for abi in arm64-v8a armeabi-v7a x86_64 x86; do
  python3 - "$sign_dir/pixiu-android-${abi}.apk" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1], "w") as apk:
    apk.writestr("AndroidManifest.xml", b"<manifest/>")
PY
done
sign_log="$tmp/apksigner-args"
: >"$sign_log"
stub="$tmp/apksigner"
cat >"$stub" <<'EOF'
#!/bin/sh
printf '%s\0' "$@" >> "${APKSIGNER_ARGS_NUL:?}"
if [ "$1" = "verify" ]; then
  if [ -n "${STUB_VERIFY_OUT:-}" ]; then
    printf '%s\n' "$STUB_VERIFY_OUT"
    exit "${STUB_VERIFY_STATUS:-0}"
  fi
  printf '%s\n' "Verified using v1 scheme (JAR signing): true"
  printf '%s\n' "Verified using v2 scheme (APK Signature Scheme v2): true"
  printf '%s\n' "Verified using v3 scheme (APK Signature Scheme v3): true"
  printf '%s\n' "Signer #1 certificate DN: CN=Pixiu"
  exit 0
fi
out=""
prev=""
v1=true
for arg in "$@"; do
  if [ "$prev" = "--out" ]; then
    out=$arg
  fi
  if [ "$prev" = "--v1-signing-enabled" ]; then
    v1=$arg
  fi
  prev=$arg
done
if [ -n "$out" ]; then
  if [ "$v1" != "false" ]; then
    export STUB_COMPRESS_SF=1
  fi
  python3 - "$out" <<'PY'
import io
import os
import struct
import sys
import zipfile

raw = io.BytesIO()
sf_mode = zipfile.ZIP_DEFLATED if os.environ.get("STUB_COMPRESS_SF") == "1" else zipfile.ZIP_STORED
with zipfile.ZipFile(raw, "w") as apk:
    apk.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n")
    sf = zipfile.ZipInfo("META-INF/PIXIU.SF")
    sf.compress_type = sf_mode
    apk.writestr(sf, "Signature-Version: 1.0\n")
    apk.writestr("META-INF/PIXIU.RSA", b"\x30\x03\x02\x01\x00")
    apk.writestr("AndroidManifest.xml", b"<manifest/>")
data = raw.getvalue()
eocd = data.rfind(b"PK\x05\x06")
cd_off = struct.unpack_from("<I", data, eocd + 16)[0]
cd_size = struct.unpack_from("<I", data, eocd + 12)[0]
padding = (4096 - (cd_off % 4096)) % 4096
block = bytearray(4096)
size_field = 4096 - 8
struct.pack_into("<Q", block, 0, size_field)
struct.pack_into("<Q", block, 4096 - 24, size_field)
block[4096 - 16:] = b"APK Sig Block 42"
before = data[:cd_off] + bytes(padding)
eocd_out = bytearray(data[eocd:eocd + 22])
struct.pack_into("<I", eocd_out, 16, len(before) + len(block))
open(sys.argv[1], "wb").write(before + block + data[cd_off:cd_off + cd_size] + eocd_out + data[eocd + 22:])
PY
fi
exit 0
EOF
cat >"$tmp/zipalign" <<'EOF'
#!/bin/sh
if [ "$1" = "-c" ]; then
  exit 0
fi
cp "$4" "$5"
EOF
cat >"$tmp/jarsigner" <<'EOF'
#!/bin/sh
if [ "$1" = "-verify" ]; then
  printf '%s\n' "jar verified."
  exit 0
fi
prev=""
signed=""
for arg in "$@"; do
  if [ "$prev" = "-signedjar" ]; then
    signed=$arg
  fi
  prev=$arg
done
src=""
for arg in "$@"; do
  if [ -f "$arg" ]; then
    src=$arg
  fi
done
# JDK 17 jarsigner deflates all three signature entries.
python3 - "$src" "$signed" <<'PYZIP'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as apk:
    apk.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n")
    apk.writestr("META-INF/PIXIU.SF", "Signature-Version: 1.0\n")
    apk.writestr("META-INF/PIXIU.RSA", b"certificate")
    for info in src.infolist():
        apk.writestr(info, src.read(info))
PYZIP
EOF
cat >"$tmp/aapt" <<'EOF'
#!/bin/sh
printf "%s\n" "sdkVersion:'26'"
EOF
cat >"$tmp/javac" <<'EOF'
#!/bin/sh
exit 0
EOF
cat >"$tmp/java" <<'EOF'
#!/bin/sh
# args: -cp <classpath> AddApkSigningBlock <input> <output> ...
python3 - "$5" "$4" <<'PY'
import struct
import sys

data = open(sys.argv[2], "rb").read()
eocd = data.rfind(b"PK\x05\x06")
cd_off = struct.unpack_from("<I", data, eocd + 16)[0]
cd_size = struct.unpack_from("<I", data, eocd + 12)[0]
padding = (4096 - (cd_off % 4096)) % 4096
block = bytearray(4096)
size_field = 4096 - 8
struct.pack_into("<Q", block, 0, size_field)
struct.pack_into("<Q", block, 4096 - 24, size_field)
block[4096 - 16:] = b"APK Sig Block 42"
before = data[:cd_off] + bytes(padding)
central = data[cd_off:cd_off + cd_size]
eocd_out = bytearray(data[eocd:eocd + 22])
struct.pack_into("<I", eocd_out, 16, len(before) + len(block))
open(sys.argv[1], "wb").write(before + block + central + eocd_out + data[eocd + 22:])
PY
EOF
chmod +x "$stub" "$tmp/zipalign" "$tmp/jarsigner" "$tmp/aapt" "$tmp/javac" "$tmp/java"
keystore="$tmp/release.keystore"
printf 'ks' >"$keystore"
printf 'jar' >"$tmp/apksigner.jar"
APKSIGNER_ARGS_NUL="$sign_log"
export APKSIGNER_ARGS_NUL
export APKSIGNER="$stub"
export ZIPALIGN="$tmp/zipalign"
export JARSIGNER="$tmp/jarsigner"
export AAPT="$tmp/aapt"
export JAVAC="$tmp/javac"
export JAVA="$tmp/java"
export APKSIGNER_JAR="$tmp/apksigner.jar"
assert_ok env \
  APKSIGNER_ARGS_NUL="$sign_log" \
  ANDROID_KEYSTORE_FILE="$keystore" \
  ANDROID_KEYSTORE_PASSWORD=store-secret \
  ANDROID_KEY_ALIAS=pixiu \
  ANDROID_KEY_PASSWORD=key-secret \
  bash "$sign_android" "$sign_dir"
python3 - "$sign_dir/pixiu-android-arm64-v8a.apk" <<'PY'
import struct
import sys
data = open(sys.argv[1], "rb").read(80)
name_len = struct.unpack_from("<H", data, 26)[0]
name = data[30:30 + name_len].decode()
if name != "META-INF/MANIFEST.MF":
    raise SystemExit(name)
PY

sign_has() {
  local want="$1"
  local field
  while IFS= read -r -d '' field || [ -n "$field" ]; do
    if [ "$field" = "$want" ]; then
      return 0
    fi
  done <"$APKSIGNER_ARGS_NUL"
  return 1
}
sign_pair() {
  local flag="$1"
  local value="$2"
  local prev=""
  local field
  while IFS= read -r -d '' field || [ -n "$field" ]; do
    if [ "$prev" = "$flag" ] && [ "$field" = "$value" ]; then
      return 0
    fi
    prev="$field"
  done <"$APKSIGNER_ARGS_NUL"
  return 1
}
assert_ok sign_pair "--min-sdk-version" 21

assert_fail env \
  APKSIGNER="$stub" \
  APKSIGNER_ARGS_NUL="$sign_log" \
  ANDROID_KEYSTORE_FILE="$keystore" \
  ANDROID_KEYSTORE_PASSWORD=store-secret \
  ANDROID_KEY_ALIAS=pixiu \
  bash "$sign_android" "$sign_dir"

v2_only=$'Verified using v1 scheme (JAR signing): false\nVerified using v2 scheme (APK Signature Scheme v2): true\nVerified using v3 scheme (APK Signature Scheme v3): false\nSigner #1 certificate DN: CN=Pixiu'
assert_fail env \
  APKSIGNER="$stub" \
  APKSIGNER_ARGS_NUL="$sign_log" \
  STUB_VERIFY_OUT="$v2_only" \
  ANDROID_KEYSTORE_FILE="$keystore" \
  ANDROID_KEYSTORE_PASSWORD=store-secret \
  ANDROID_KEY_ALIAS=pixiu \
  ANDROID_KEY_PASSWORD=key-secret \
  bash "$sign_android" "$sign_dir"

debug_cert=$'Verified using v1 scheme (JAR signing): true\nVerified using v2 scheme (APK Signature Scheme v2): true\nVerified using v3 scheme (APK Signature Scheme v3): true\nSigner #1 certificate DN: CN=Android Debug, O=Android, C=US'
assert_fail env \
  APKSIGNER="$stub" \
  APKSIGNER_ARGS_NUL="$sign_log" \
  STUB_VERIFY_OUT="$debug_cert" \
  ANDROID_KEYSTORE_FILE="$keystore" \
  ANDROID_KEYSTORE_PASSWORD=store-secret \
  ANDROID_KEY_ALIAS=pixiu \
  ANDROID_KEY_PASSWORD=key-secret \
  bash "$sign_android" "$sign_dir"

rm -f "$sign_dir/pixiu-android-x86.apk"
assert_fail env \
  APKSIGNER="$stub" \
  APKSIGNER_ARGS_NUL="$sign_log" \
  ANDROID_KEYSTORE_FILE="$keystore" \
  ANDROID_KEYSTORE_PASSWORD=store-secret \
  ANDROID_KEY_ALIAS=pixiu \
  ANDROID_KEY_PASSWORD=key-secret \
  bash "$sign_android" "$sign_dir"

if [ "$fail" -ne 0 ]; then
  echo "installer workflow tests failed" >&2
  exit 1
fi
echo "installer workflow tests passed"
