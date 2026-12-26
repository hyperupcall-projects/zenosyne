#!/bin/sh
# Checks which button of the power button's menu a tilt chooses, without a device.
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
compiler=${KOTLINC:-kotlinc}
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT HUP INT TERM
"$compiler" \
    "$repo/dioxus/android/kotlin/dev/kofler/zenosyne/assist/TiltGrid.kt" \
    "$repo/dioxus/android/tests/TiltGridTest.kt" \
    -include-runtime -d "$output/tests.jar"
java -cp "$output/tests.jar" dev.kofler.zenosyne.assist.TiltGridTestKt
