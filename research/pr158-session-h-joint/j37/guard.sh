#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=4
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat ready)" = 0
test ! -e checked
python3 -B ../identity.py decode|cmp - out/decode.tree
(cd decode
  export CARGO_TARGET_DIR="$PWD/target-guards"
  cargo fmt --all -- --check
  cargo test --locked -p nazo-state --lib --test databases --test read_many --test byte_memory --test ttl -- --test-threads=2
  cargo test --locked --all-features -p nazo-state --lib --test databases --test read_many --test byte_memory --test ttl_durable -- --test-threads=2
  cargo clippy --locked --all-features --all-targets -p nazo-state -p nazo-state-server -- -D warnings
  cargo test --locked -p nazo-state-server --lib --test embedded_commands --test diagnostics_families -- --test-threads=2
) >out/guard.log 2>&1
test "$(grep -c 'owned_and_borrowed_multi_reads_agree_on_non_strings_and_escapes ... ok' out/guard.log)" = 2
find decode/target-guards/debug/build/nazo-state -name 'nazo_state-*' -type f -perm -111 -print0|sort -z|xargs -0 -r sha256sum >out/guard.id
test "$(wc -l <out/guard.id)" -ge 2
grep 'owned_and_borrowed_multi_reads_agree_on_non_strings_and_escapes ... ok' out/guard.log >out/guard.txt
echo 0 >checked
