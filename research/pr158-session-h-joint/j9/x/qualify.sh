#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0
unset H_COMPENSATION_COST
# No time measurement in this fixture. Failing negative is diagnostic only.
bin/w8-charge charge 0 0 0 0 64 >out/mask.jsonl
rc=0
H_COMPENSATION_COST=1 bin/w8-charge skipped 0 0 0 0 64 >out/negative.txt 2>&1 || rc=$?
test "$rc" = 101
grep -F 'left: (0, 0)' out/negative.txt
grep -F 'right: (1, 40)' out/negative.txt
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
for n in merged pulse;do
    mkdir "test-$n"
    for p in Cargo.toml Cargo.lock rust-toolchain.toml src crates examples tests tools README.md;do cp -a "$n/$p" "test-$n/";done
    cmp "test-$n/src/byte_memory/usage.rs" "$n/src/byte_memory/usage.rs"
    cat proof.rs >>"test-$n/src/byte_memory/usage.rs"
    (cd "test-$n";cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2) >"out/$n-test.log" 2>&1
done
grep '^test result:' out/*-test.log
