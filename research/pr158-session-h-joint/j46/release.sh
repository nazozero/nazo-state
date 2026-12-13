#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ready)" = 0
python3 -B ../identity.py retired|cmp - out/retired.tree
(cd retired;CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server)>out/release.log 2>&1
python3 -B ../identity.py retired|cmp - out/retired.tree
s=retired/target-builtin/release/nazo-state-server
sha256sum "$s" >out/retired.id
readelf -n "$s"|grep 'Build ID' >>out/retired.id
date -u;echo 0 >built
