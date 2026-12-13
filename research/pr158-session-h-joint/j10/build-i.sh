#!/bin/bash
set -eu
# CPU budget 8 logical processors on five core IDs. Only one optimized build at once.
while ! test -s get.rc;do sleep 4;done
test "$(cat get.rc)" = 0
sed -n '/^build(){/,/^}/p' build.sh >build-function.sh
source build-function.sh
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
rustc --edition 2024 -O sq6-r1/client.rs -o tcp/client
for a in "$@";do
    echo "begin $a $(date -u)"
    (build "$a") >"out/release-$a.log" 2>&1
    echo "done $a $(date -u)"
done
