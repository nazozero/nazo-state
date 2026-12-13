#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ready)" = 0
test ! -e bound
python3 -B ../identity.py anchor|cmp - out/anchor.tree
mkdir bound
tar -C anchor --exclude='target*' -cf - .|tar -C bound -xf -
python3 -B change.py
rustfmt --edition 2024 --config skip_children=true bound/crates/nazo-state-server/src/{diagnostics,client}.rs
python3 -B ../identity.py bound|tee out/bound.tree
diff -qr anchor/crates bound/crates >out/changes.txt||test $? = 1
test "$(wc -l <out/changes.txt)" = 2
date -u;echo 0 >ready-bound
(cd bound;CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server)>out/bound-release.log 2>&1
python3 -B ../identity.py bound|cmp - out/bound.tree
s=bound/target-builtin/release/nazo-state-server
sha256sum "$s" >out/bound.id
readelf -n "$s"|grep 'Build ID' >>out/bound.id
date -u;echo 0 >built-bound
