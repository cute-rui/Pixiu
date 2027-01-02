#!/bin/bash
set -euo pipefail
outputs=android-client/app/build/outputs/apk
adb install "$outputs/debug/app-debug.apk"
adb install "$outputs/androidTest/debug/app-debug-androidTest.apk"
adb shell am instrument -w -e class io.netbird.client.ConnectionTest \
    io.github.cute_rui.pixiu.test/androidx.test.runner.AndroidJUnitRunner | tee "$RUNNER_TEMP/pixiu-transitions"
grep -q 'OK (' "$RUNNER_TEMP/pixiu-transitions"
adb uninstall io.github.cute_rui.pixiu.test
adb uninstall io.github.cute_rui.pixiu
apk=signed/pixiu-android-x86_64.apk
test -f "$apk" || apk=android-client/app/build/outputs/apk/debug/app-debug.apk
adb install "$apk"
adb shell dumpsys package io.github.cute_rui.pixiu > "$RUNNER_TEMP/pixiu-package"
grep -F "versionName=$PIXIU_VERSION_NAME" "$RUNNER_TEMP/pixiu-package"
grep -F "versionCode=$((10000 + GITHUB_RUN_NUMBER)) " "$RUNNER_TEMP/pixiu-package"
adb shell am start -W -n io.github.cute_rui.pixiu/io.netbird.client.PixiuActivity
trap 'adb exec-out screencap -p > native-android-last.png; adb logcat -d -s AndroidRuntime:E nsh:E' EXIT
python3 native/android/navigation.py
