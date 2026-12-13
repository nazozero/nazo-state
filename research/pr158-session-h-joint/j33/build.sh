#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
test ! -e built-local
python3 -B identity.py local | cmp - out/local.tree
cmp local/Cargo.lock anchor/Cargo.lock
date -u
(cd local; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/local-release.log 2>&1
python3 -B identity.py local|cmp - out/local.tree
echo 0 >built-local
date -u
