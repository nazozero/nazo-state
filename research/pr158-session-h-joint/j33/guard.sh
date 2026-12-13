#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=5
unset LD_PRELOAD H_COMPENSATION_COST RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test ! -e guard-ok
(
    cd local
    export CARGO_TARGET_DIR="$PWD/target-check"
    cargo fmt --all -- --check
    cargo test --locked -p nazo-state --lib --test byte_memory --test compact_refill --test compact_deadline --test ttl -- --test-threads=2
    cargo test --locked --all-features -p nazo-state --lib --test byte_memory --test compact_refill --test compact_deadline --test ttl --test storage_capacity --test ttl_durable -- --test-threads=2
    cargo clippy --locked --all-features --all-targets -p nazo-state -p nazo-state-server -- -D warnings
    cargo test --locked --all-features -p nazo-state-server --lib --test diagnostics_families --test embedded_commands -- --test-threads=2
) >out/guard.log 2>&1
echo 0 >guard-ok
date -u
