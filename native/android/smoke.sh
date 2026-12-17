#!/bin/bash
set -euo pipefail
adb install android-client/app/build/outputs/apk/debug/app-debug.apk
adb shell am start -W -n io.netbird.client/.PixiuActivity
trap 'adb exec-out screencap -p > native-android-last.png; adb logcat -d -s AndroidRuntime:E nsh:E' EXIT
python3 native/android/navigation.py
