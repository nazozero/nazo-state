#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=3
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat built)" = 0
for a in same local;do
    d=check-$a
    if test ! -e "$d";then
        mkdir "$d"
        tar -C "$a" --exclude='target*' -cf - .|tar -C "$d" -xf -
        python3 -B ../identity.py "$d"|sed "s/^$d /$a /"|cmp - out/$a.tree
        t="$d/src/byte_memory/table/memory_tests.rs"
        printf '\n' >>"$t";cat extra.rs >>"$t"
        rustfmt --edition 2024 "$t"
    fi
    python3 -B ../identity.py "$d" >out/$d.tree
    (cd "$d"
        export CARGO_TARGET_DIR="$PWD/target-guards"
        cargo fmt --all -- --check
        cargo test --locked --lib -p nazo-state --all-features memory_tests -- --test-threads=2
        if test "$a" = local;then
            cargo test --locked --lib -p nazo-state -- --test-threads=2
            cargo clippy --locked -p nazo-state --lib --all-features -- -D warnings
        fi
    ) >out/check-$a.log 2>&1
    grep -q 'accounted_replacement_keeps_heap_ownership_and_totals ... ok' out/check-$a.log
    grep 'test result:' out/check-$a.log >out/check-$a.txt
    echo 0 >"checked-$a"
done
echo 0 >checked
