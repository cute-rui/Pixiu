#!/usr/bin/env bash
# Fixture tests for the rolling prerelease and Android signing.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
publish="$root/.github/scripts/publish-rolling-prerelease.sh"
fail=0
export PIXIU_VERSION_NAME="0.3.0+abc1234"
export GITHUB_RUN_NUMBER=27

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
if [ "$1" = release ] && { [ "$2" = create ] || [ "$2" = edit ]; }; then
  prev=""
  for arg in "$@"; do
    if [ "$prev" = --notes-file ]; then
      grep -Fqx '<!-- pixiu-build 0.3.0+abc1234 27 -->' "$arg" || exit 1
      exit 0
    fi
    prev="$arg"
  done
  exit 1
fi
case "$1 $2" in
  "release delete"|"release upload") exit 0 ;;
esac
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

run_publish() {
  rm -f "$1/SHA256SUMS"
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
mkdir -p "$assets"
packages=(
  pixiu-linux-amd64.tar.gz pixiu-darwin-arm64.tar.gz pixiu-windows-amd64.zip
  pixiu-android-arm64-v8a.apk pixiu-android-x86_64.apk
  Pixiu-unsigned.ipa Pixiu-simulator.zip
)
for name in "${packages[@]}"; do
  printf '%s' "$name" > "$assets/$name"
done

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=abc123 FAKE_MAIN_SHA=abc123 run_publish "$assets"
if has_arg "delete" || has_arg "create"; then
  echo "FAIL: same commit should attach, not replace" >&2
  fail=1
fi
assert_ok has_arg "upload"
assert_ok has_arg "--clobber"
assert_ok has_arg "edit"
assert_ok has_arg "Pixiu 0.3.0+abc1234"
for name in "${packages[@]}" SHA256SUMS; do
  assert_ok has_arg "$assets/$name"
done
(cd "$assets" && sha256sum -c SHA256SUMS)

FAKE_RELEASE_EXISTS=1 FAKE_RELEASE_SHA=oldsha FAKE_MAIN_SHA=abc123 run_publish "$assets"
assert_ok has_arg "delete"
assert_ok has_arg "--cleanup-tag"
assert_ok has_arg "create"
assert_ok has_arg "--prerelease"
assert_ok has_arg "--latest=false"
assert_ok has_arg "--target"
assert_ok has_arg "abc123"
assert_ok has_arg "prerelease"
assert_ok has_arg "Pixiu 0.3.0+abc1234"

FAKE_RELEASE_EXISTS=0 FAKE_MAIN_SHA=abc123 run_publish "$assets"
if has_arg "delete" || has_arg "upload"; then
  echo "FAIL: a new release should only be created" >&2
  fail=1
fi
assert_ok has_arg "create"
assert_ok has_arg "Pixiu 0.3.0+abc1234"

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

FAKE_LATEST_TAG=prerelease FAKE_RELEASE_EXISTS=1 assert_fail run_publish "$assets"

assert_rejected() {
  assert_fail run_publish "$assets"
  assert_ok test ! -s "$GH_ARGS_NUL"
}
touch "$assets/pixiu-android.apk"
assert_rejected
rm "$assets/pixiu-android.apk"
mv "$assets/Pixiu-unsigned.ipa" "$tmp/"
assert_rejected
cp "$tmp/Pixiu-unsigned.ipa" "$assets/other.ipa"
assert_rejected
mv "$assets/other.ipa" "$assets/Pixiu-unsigned.ipa"
: >"$assets/Pixiu-unsigned.ipa"
assert_rejected

sign_android="$root/.github/scripts/sign-android-apks.sh"
sign_dir="$tmp/sign-apks"
mkdir -p "$sign_dir"
for abi in arm64-v8a x86_64; do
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
exit 1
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
export ANDROID_KEYSTORE_FILE="$keystore"
export ANDROID_KEYSTORE_PASSWORD=store-secret
export ANDROID_KEY_ALIAS=pixiu
export ANDROID_KEY_PASSWORD=key-secret
sign=(bash "$sign_android" "$sign_dir")
assert_ok "${sign[@]}"
python3 - "$sign_dir/pixiu-android-arm64-v8a.apk" <<'PY'
import struct
import sys
data = open(sys.argv[1], "rb").read(80)
name_len = struct.unpack_from("<H", data, 26)[0]
name = data[30:30 + name_len].decode()
if name != "META-INF/MANIFEST.MF":
    raise SystemExit(name)
PY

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

assert_fail env -u ANDROID_KEY_PASSWORD "${sign[@]}"
v2_only=$'Verified using v1 scheme (JAR signing): false\nVerified using v2 scheme (APK Signature Scheme v2): true\nVerified using v3 scheme (APK Signature Scheme v3): false\nSigner #1 certificate DN: CN=Pixiu'
assert_fail env STUB_VERIFY_OUT="$v2_only" "${sign[@]}"
debug_cert=$'Verified using v1 scheme (JAR signing): true\nVerified using v2 scheme (APK Signature Scheme v2): true\nVerified using v3 scheme (APK Signature Scheme v3): true\nSigner #1 certificate DN: CN=Android Debug, O=Android, C=US'
assert_fail env STUB_VERIFY_OUT="$debug_cert" "${sign[@]}"

touch "$sign_dir/pixiu-android-x86.apk"
assert_fail "${sign[@]}"
rm "$sign_dir/pixiu-android-x86_64.apk"
assert_fail "${sign[@]}"
rm "$sign_dir/pixiu-android-x86.apk"
assert_fail "${sign[@]}"

if [ "$fail" -ne 0 ]; then
  echo "release tests failed" >&2
  exit 1
fi
echo "release tests passed"
