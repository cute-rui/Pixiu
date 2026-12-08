#!/usr/bin/env bash
# Copy Gradle ABI-split release APKs to pixiu-android-<abi>.apk.
# Expected Gradle names look like app-arm64-v8a-release.apk.
# A universal APK is refused. Signature checks stay in android.yml.
set -euo pipefail

src="${1:?apk directory is required}"
dest="${2:?dist directory is required}"

if [ ! -d "$src" ]; then
  echo "apk directory not found: $src" >&2
  exit 1
fi

mkdir -p "$dest"
rm -f "$dest"/pixiu-android-*.apk "$dest"/pixiu-android.apk "$dest"/pixiu-android.aab

shopt -s nullglob
apks=("$src"/*.apk)
if [ "${#apks[@]}" -eq 0 ]; then
  echo "no release apks in $src" >&2
  exit 1
fi

declare -A staged=()
want=(arm64-v8a armeabi-v7a x86_64 x86)

for apk in "${apks[@]}"; do
  base=$(basename "$apk")
  abi=""
  case "$base" in
    *unsigned*)
      echo "release apk is unsigned: $base" >&2
      exit 1
      ;;
    *universal*)
      echo "universal apk is not published: $base" >&2
      exit 1
      ;;
    *arm64-v8a*) abi=arm64-v8a ;;
    *armeabi-v7a*) abi=armeabi-v7a ;;
    *x86_64*) abi=x86_64 ;;
    *x86*) abi=x86 ;;
    *)
      echo "release apk has no ABI split: $base" >&2
      exit 1
      ;;
  esac
  if [ -n "${staged[$abi]:-}" ]; then
    echo "duplicate $abi apk: $base" >&2
    exit 1
  fi
  cp "$apk" "$dest/pixiu-android-${abi}.apk"
  staged[$abi]=1
done

for abi in "${want[@]}"; do
  if [ -z "${staged[$abi]:-}" ]; then
    echo "missing $abi release apk" >&2
    exit 1
  fi
  bytes=$(stat -c%s "$dest/pixiu-android-${abi}.apk")
  echo "apk pixiu-android-${abi}.apk ${bytes} bytes"
done

if [ "${#staged[@]}" -ne "${#want[@]}" ]; then
  echo "expected ${#want[@]} ABI apks, staged ${#staged[@]}" >&2
  exit 1
fi
