#!/bin/bash
set -euo pipefail
root=$PWD
export PIXIU_RES="$RUNNER_TEMP/pixiu-res"
python3 native/android/restrictions.py "$PIXIU_RES"
export PIXIU_LIBS="$RUNNER_TEMP/native-libs"
export NSH_JAVA="$GITHUB_WORKSPACE/nsh-source/crates/nsh-platform-android/java"
ndk="$ANDROID_HOME/ndk/27.2.12479018/toolchains/llvm/prebuilt/linux-x86_64/bin"
export PATH="$ndk:$PATH"
cd native
for target in x86_64-linux-android aarch64-linux-android; do
  abi=x86_64
  if [[ "$target" == aarch64* ]]; then abi=arm64-v8a; fi
  t=${target//-/_}
  export "CARGO_TARGET_${t^^}_LINKER=${target}26-clang"
  export "CC_$t=${target}26-clang" "AR_$t=llvm-ar"
  cargo rustc --locked --release --target "$target" -p pixiu-ui --lib --crate-type cdylib -- -C link-arg=-Wl,-z,max-page-size=16384
  mkdir -p "$PIXIU_LIBS/$abi"
  llvm-strip -o "$PIXIU_LIBS/$abi/libnsh.so" "target/$target/release/libpixiu_ui.so"
done
cd "$root/android-client"
bash gradlew -I "$root/native/android/host.gradle" :app:assembleDebug :app:assembleDebugAndroidTest
