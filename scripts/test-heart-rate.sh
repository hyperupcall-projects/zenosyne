#!/bin/sh
# Regression tests for reading a Bluetooth heart rate sensor, without a device.
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
compiler=${KOTLINC:-kotlinc}
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT HUP INT TERM
"$compiler" \
    "$repo/dioxus/android/kotlin/dev/kofler/zenosyne/fitness/HeartRate.kt" \
    "$repo/dioxus/android/tests/HeartRateTest.kt" \
    -include-runtime -d "$output/tests.jar"
java -cp "$output/tests.jar" dev.kofler.zenosyne.fitness.HeartRateTestKt
