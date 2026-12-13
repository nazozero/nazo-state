#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST CARGO_TARGET_DIR
test "$(cat staged)" = 0
mkdir control
tar -C local --exclude='target*' --exclude=.git -cf - .|tar -C control -xf -
python3 -B control.py
(cd control;cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2
cargo test --locked -p nazo-state --lib transition_proof -- --nocapture --test-threads=1) >out/control.log 2>&1
grep -E 'test result|layout totals=' out/control.log
python3 -B identity.py local|cmp - out/local.tree
echo 0 >checked
