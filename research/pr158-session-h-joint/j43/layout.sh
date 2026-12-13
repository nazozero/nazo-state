#!/bin/bash
set -euo pipefail
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
test ! -f out/short.jsonl
for a in anchor bound;do
    python3 -B ../identity.py "$a" |cmp - "out/$a.tree"
    mkdir "$a-layout"
    tar -C "$a" --exclude='target*' -cf - .|tar -C "$a-layout" -xf -
    cat layout.rs >> "$a-layout/crates/nazo-state-server/src/diagnostics.rs"
    (cd "$a-layout";CARGO_TARGET_DIR="$PWD/target-extra" cargo test --locked -j 3 -p nazo-state-server --lib h43_ownership_layout -- --nocapture) >out/layout-$a.log 2>&1
    grep 'H43 Record=' out/layout-$a.log
    test ! -f out/short.jsonl
done >out/layout.txt
echo 0 >out/layout.ok
