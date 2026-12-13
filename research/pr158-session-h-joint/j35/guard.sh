#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=4
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
for a in local reuse;do
    if test "$a" = local;then path=../joint33/local;else path=reuse;fi
    b=check-$a
    if test ! -d "$b";then
    mkdir "$b"
    tar -C "$path" --exclude='target*' -cf - .|tar -C "$b" -xf -
    python3 -B ../identity.py "$b" |sed "s/^$b /$a /"|cmp - out/$a.tree
    cp extra.rs "$b"/extra.rs
    (cd "$b"; test -e extra.rs
     t=src/byte_memory/table/memory_tests.rs
     printf '\n' >>"$t"
     cat extra.rs >>"$t"
     rustfmt --edition 2024 "$t"
     export CARGO_TARGET_DIR="$PWD/target-guards"
     cargo test --locked --all-features -p nazo-state --lib permanent_resize_observes -- --nocapture
     if test "$a" = reuse;then
         cargo fmt --all -- --check
         cargo test --locked -p nazo-state --lib --test byte_memory --test ttl --test compact_refill --test compact_deadline -- --test-threads=2
         cargo test --locked -p nazo-state --all-features --lib --test byte_memory --test ttl --test compact_refill --test compact_deadline --test storage_capacity --test ttl_durable -- --test-threads=2
         cargo clippy --locked --all-features --all-targets -p nazo-state -p nazo-state-server -- -D warnings
         cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test embedded_commands -- --test-threads=2
     fi) >out/check-$a.log 2>&1
    python3 -B ../identity.py "$b" >out/checked-$a.tree
    fi
    python3 -B ../identity.py "$b"|cmp - out/checked-$a.tree
    grep -q 'permanent_resize_observes_one_live_owner_and_can_still_promote ... ok' out/check-$a.log
    test ! -e checked-$a
    sha256sum "$b"/src/byte_memory/table/memory_tests.rs >out/checked-$a.id
    find "$b"/target-guards/debug/build/nazo-state -name 'nazo_state-*' -type f -perm -111 -print0|sort -z|xargs -0 -r sha256sum >>out/checked-$a.id
    test "$(wc -l <out/checked-$a.id)" -ge 2
    echo 0 >checked-$a
done
date -u
