#!/usr/bin/env bash
set -euo pipefail

target=$1
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
tests=(-p nazo-state --locked --features disk)
suites=(--test portability --test pubsub --test disk_tier --test cross_recovery)
if [[ "$target" == x86_64-linux-android ]]; then
    suites+=(--lib)
fi
cargo test "${tests[@]}" --target "$target" --no-run --message-format=json \
    "${suites[@]}" > "$root/build.json"

executable() {
    jq -er --arg name "$1" 'select(.target.name == $name and .executable) | .executable' "$root/build.json"
}

if [[ "$target" == x86_64-linux-android ]]; then
    dir=$(adb shell mktemp -d /data/local/tmp/nazo.XXXXXXXX)
    trap 'adb shell rm -rf "$dir"; rm -rf "$root"' EXIT
    run() {
        adb shell "TMPDIR=$dir NAZO_CROSS_DIR=$dir/state NAZO_CROSS_PHASE=${2:-} $dir/$1"
    }
    install_test() { adb push "$1" "$dir/$2"; }
    install_test "$(executable nazo_state)" nazo_state
    adb shell "TMPDIR=$dir $dir/nazo_state journal::fixed::tests::"
    clear_store() { adb shell rm -rf "$dir/state"; }
    upload() { adb push "$root/state" "$dir/state"; }
    download() { adb pull "$dir/state" "$root/state"; }
else
    device=$2
    dir=$(mktemp -d "$HOME/Library/Developer/CoreSimulator/Devices/$device/data/tmp/nazo.XXXXXXXX")
    trap 'rm -rf "$dir" "$root"' EXIT
    run() {
        SIMCTL_CHILD_TMPDIR="$dir" SIMCTL_CHILD_NAZO_CROSS_DIR="$dir/state" SIMCTL_CHILD_NAZO_CROSS_PHASE="${2:-}" \
            xcrun simctl spawn "$device" "$dir/$1"
    }
    install_test() {
        cp "$1" "$dir/$2"
        codesign --force --sign - "$dir/$2"
    }
    clear_store() { rm -rf "$dir/state"; }
    upload() { cp -R "$root/state" "$dir/state"; }
    download() { cp -R "$dir/state" "$root/state"; }
fi

for test in portability pubsub disk_tier cross_recovery; do
    exe=$(executable "$test")
    install_test "$exe" "$test"
done

host() {
    NAZO_CROSS_DIR="$root/state" NAZO_CROSS_PHASE="$1" cargo test "${tests[@]}" --test cross_recovery
}

run portability
run pubsub
run disk_tier
echo "Host WAL -> $target checkpoint and tail -> host"
host write
upload
run cross_recovery checkpoint
rm -rf "$root/state"
download
host read

echo "$target abrupt exit -> $target recovery -> host checkpoint and tail -> $target"
clear_store
status=0
run cross_recovery write-exit || status=$?
test "$status" = 75
run cross_recovery reopen
rm -rf "$root/state"
download
host checkpoint
clear_store
upload
run cross_recovery read
