#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
unset LD_PRELOAD H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
test "$(cat out/correct-bound.rc)" = 0
(
cd bound
cargo fmt --all -- --check
cargo test --locked -j5 -p nazo-state-server --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test engine_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
cargo test --locked -j5 -p nazo-state-server --test tcp -- memory_expiration_and_ttl_reads_preserve_frequency monitor diagnostic slowlog commandstats pipeline --test-threads=1
cargo test --locked -j5 -p nazo-state-server --no-default-features --lib -- diagnostics:: client::clock_tests:: --test-threads=1
cargo clippy --workspace --all-targets --all-features --locked -j5 -- -D warnings
) >out/gates-bound.log 2>&1
(
cd borrow
cargo fmt --all -- --check
cargo test --locked -j5 -p nazo-state-server --lib --test diagnostics_families --test embedded_commands --test client_replies --test command_routes --test engine_routes --test session_routes --test lua_trace_hooks --test client_tracking -- --test-threads=3
cargo clippy --workspace --all-targets --all-features --locked -j5 -- -D warnings
) >out/gates-borrow.log 2>&1
