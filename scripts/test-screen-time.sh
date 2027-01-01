#!/bin/sh
# Regression tests for the Android screen-time rules (timetables, limits,
# focus, websites, held notifications) and of how time is counted, without a
# device.
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
compiler=${KOTLINC:-kotlinc}
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT HUP INT TERM
"$compiler" \
    "$repo/dioxus/android/kotlin/dev/kofler/zenosyne/screentime/Rules.kt" \
    "$repo/dioxus/android/kotlin/dev/kofler/zenosyne/screentime/Counting.kt" \
    "$repo/dioxus/android/tests/ScreenTimeRulesTest.kt" \
    -include-runtime -d "$output/tests.jar"
java -cp "$output/tests.jar" dev.kofler.zenosyne.screentime.ScreenTimeRulesTestKt
