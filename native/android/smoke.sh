#!/bin/bash
set -euo pipefail
apk=signed/pixiu-android-x86_64.apk
test -f "$apk" || apk=android-client/app/build/outputs/apk/debug/app-debug.apk
adb install "$apk"
adb shell am start -W -n io.github.cute_rui.pixiu/io.netbird.client.PixiuActivity
trap 'adb exec-out screencap -p > native-android-last.png; adb logcat -d -s AndroidRuntime:E nsh:E' EXIT
python3 native/android/navigation.py
