#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=3
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
test "$(cat ready-$1)" = 0
test ! -e "checked-$1"
python3 -B ../identity.py "$1"|cmp - "out/$1.tree"
(cd "$1"
    export CARGO_TARGET_DIR="$PWD/target-guards"
    cargo fmt --all -- --check
    cargo test --locked -p nazo-state-server --lib --test embedded_commands --test client_replies --test diagnostics_families --test tcp -- --test-threads=2
    cargo test --locked -p nazo-state-server --no-default-features --lib -- --test-threads=2
    cargo clippy --locked -p nazo-state-server --all-features --all-targets -- -D warnings
) >out/check-$1.log 2>&1
grep 'test result:' "out/check-$1.log" >"out/check-$1.txt"
echo 0 >"checked-$1"
