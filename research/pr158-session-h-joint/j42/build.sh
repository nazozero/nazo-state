#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat checked-direct)" = 0
test "$(cat guard.rc)" = 0
test "$(cat ../hint41/drive.rc)" = 0
test ! -e built-direct
date -u
(cd direct;CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server)>out/direct-release.log 2>&1
python3 -B ../identity.py direct|cmp - out/direct.tree
s=direct/target-builtin/release/nazo-state-server
sha256sum "$s" >out/direct.id
readelf -n "$s"|grep 'Build ID' >>out/direct.id
date -u;echo 0 >built-direct
