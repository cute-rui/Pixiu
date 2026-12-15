#!/usr/bin/env bash
# Pushes the prepared files and runs the sjc exit instrumentation test.
# The files are not printed.
set -euo pipefail

adb push "${RUNNER_TEMP}/device-material" /data/local/tmp/pixiu-material
adb push "${RUNNER_TEMP}/sjc-profile.yaml" /data/local/tmp/pixiu-profile
adb shell chmod 644 /data/local/tmp/pixiu-material /data/local/tmp/pixiu-profile

cd android-client
chmod +x ./gradlew
./gradlew --no-daemon connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.class=io.netbird.client.e2e.SjcExitTest \
  -Pandroid.testInstrumentationRunnerArguments.material=/data/local/tmp/pixiu-material \
  -Pandroid.testInstrumentationRunnerArguments.profile=/data/local/tmp/pixiu-profile
