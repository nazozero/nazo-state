#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=3
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat ready)" = 0
test ! -e checked
python3 -B ../identity.py delta|cmp - out/delta.tree
(cd delta
  export CARGO_TARGET_DIR="$PWD/target-guards"
  cargo fmt --all -- --check
  cargo test --locked -p nazo-state --lib --test byte_memory --test ttl --test compact_refill --test compact_deadline -- --test-threads=2
  cargo test --locked -p nazo-state --all-features --lib --test byte_memory --test ttl --test compact_refill --test compact_deadline --test storage_capacity --test ttl_durable -- --test-threads=2
  cargo clippy --locked --all-features --all-targets -p nazo-state -p nazo-state-server -- -D warnings
  cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test embedded_commands -- --test-threads=2
) >out/guard.log 2>&1
grep -E 'test result:|accounted_replacement_keeps_heap_ownership_and_totals|permanent_resize_observes_one_live_owner' out/guard.log >out/guard.txt
for name in accounted_replacement_keeps_heap_ownership_and_totals permanent_resize_observes_one_live_owner;do
    test "$(grep -c "$name.*ok" out/guard.txt)" -ge 1
done
find delta/target-guards/debug/build/nazo-state -name 'nazo_state-*' -type f -perm -111 -print0|sort -z|xargs -0 -r sha256sum >out/guard.id
test "$(wc -l <out/guard.id)" -ge 2
echo 0 >checked
