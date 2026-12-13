#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir -p out
test ! -e test-pull
mkdir test-pull
tar xf ../sq6-r1/head.tar.gz -C test-pull
(cd test-pull;git apply ../../sq6-r1/control.diff)
python3 -B pull.py test-pull
rustfmt --edition 2024 --config skip_children=true test-pull/crates/nazo-state-server/src/{diagnostics.rs,session/info.rs}
diff -qr test-pull/crates/nazo-state-server/src pull/crates/nazo-state-server/src
(
 cd test-pull
 cargo test --locked -j5 -p nazo-state-server --lib --test tcp --test embedded_commands -- diagnostics:: client::clock_tests:: memory_expiration_and_ttl_reads_preserve_frequency wire_and_binary_commands_accept_the_same_wide_and_streamed_requests native_and_command_clients_use_the_same_bytes_and_script_libraries --test-threads=1
 cargo test --locked -j5 -p nazo-state-server --test diagnostics_families -- --test-threads=1
 cargo test --locked -j5 -p nazo-state-server --no-default-features --lib -- diagnostics:: --test-threads=1
) >out/t-pull.log 2>&1 &
p=$!
mkdir test-fold
tar xf ../sq6-r1/fixed.tar.gz -C test-fold
(cd test-fold;git apply --exclude=src/byte_memory/usage.rs ../pock8.diff)
python3 -B install.py test-fold fold.rs
rustfmt --edition 2024 --config skip_children=true test-fold/src/byte_memory/usage.rs
diff -qr test-fold/src fold/src
cat proof.rs >>test-fold/src/byte_memory/usage.rs
(cd test-fold; cargo test --locked -j5 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2) >out/t-fold.log 2>&1 &
q=$!
python3 -B model.py >out/model.jsonl
wait "$p"
wait "$q"
grep -E 'test result:|FAILED' out/t-{pull,fold}.log
