#!/usr/bin/env bash
# Same Scratch as replay-current.sh ... j7. The test-only copy forgoes release measurement.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")/.." && pwd)
cd "$2"
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_TARGET_DIR="$PWD/report-tests" CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
for a in byneed quietlane oneevent; do
    (
        cd "$a"
        cargo clippy -j6 --locked --all-targets --all-features -p nazo-state-server -- -D warnings
        cargo check -j6 --locked --all-targets --no-default-features -p nazo-state-server
    )
done
for a in neat byneed quietlane oneevent;do
    git clone -q --local --no-checkout "$repo" "verify-$a"
    (
        cd "verify-$a"
        git checkout -q --detach f8528fa4f3557bde7b89352c5254baedbc622367
        phase=j7
        if [ "$a" = neat ];then phase=j5;fi
        git apply --index "$tools/$phase/$a.diff"
        test "$(git write-tree)" = "$(git -C "../$a" write-tree)"
        d=crates/nazo-state-server/src/diagnostics
        git apply --include="$d/counter_tests.rs" "$tools/j3/bank.diff"
        test "$(git hash-object "$d/counter_tests.rs")" = a2ed693bf34c84349a44063df564aa2e53897524
        sed -i '/^mod cpu;$/i #[cfg(test)]\nmod counter_tests;' "$d.rs"
        if [ "$a" != neat ];then
          sed -i 's/\.totals()/\.totals(true, |_| true)/g' "$d/counter_tests.rs"
        fi
        cargo test --locked -j6 -p nazo-state-server --lib -- diagnostics::counter_tests:: --test-threads=1
        cargo test --locked -j6 -p nazo-state-server --lib --no-default-features -- diagnostics::counter_tests:: --test-threads=1
    )
done
