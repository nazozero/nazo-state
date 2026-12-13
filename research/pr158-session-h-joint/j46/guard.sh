#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=5
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
test "$(cat probe.rc)" = 0
test "$(cat ready)" = 0
python3 -B ../identity.py retired|cmp - out/retired.tree
(cd retired
    export CARGO_TARGET_DIR="$PWD/../target-probe"
    cargo fmt --all -- --check
    cargo test --locked -p nazo-state-server --lib --test embedded_commands --test client_replies --test diagnostics_families -- --test-threads=2
    cargo test --locked -p nazo-state-server --no-default-features --lib -- --test-threads=2
    cargo clippy --locked -p nazo-state-server --all-features --all-targets -- -D warnings
)>out/guards.log 2>&1
grep -E 'test result:|closed_embedded_clients_release_registration|idle_handle_does_not_extend' out/guards.log >out/guards.txt
for name in closed_embedded_clients_release_registration an_idle_handle_does_not_extend;do
    test "$(grep -c "$name.*ok" out/guards.txt)" -ge 2
done
find target-probe/debug/build/nazo-state-server -name 'nazo_state_server-*' -type f -perm -111 -print0|sort -z|xargs -0 -r sha256sum >out/guard.id
test -s out/guard.id
bash probe.sh retired
echo 0 >checked
