#!/bin/bash
set -eu
adb install android-client/app/build/outputs/apk/debug/app-debug.apk
adb shell am start -W -n io.netbird.client/.PixiuActivity
for attempt in {1..20}; do
  sleep 2
  adb shell uiautomator dump /sdcard/window.xml >/dev/null || continue
  if adb exec-out cat /sdcard/window.xml | grep -q '流量路径'; then
    adb exec-out screencap -p > native-android.png
    exit 0
  fi
done
adb logcat -d -s AndroidRuntime:E nsh:E
exit 1
