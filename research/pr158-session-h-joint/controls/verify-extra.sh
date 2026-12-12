#!/usr/bin/env bash
# In the finished scratch of replay-current.sh, with FULL_REPO as the sole argument.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
data=$(cd "$(dirname "$0")/.." && pwd)
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/tests-independent"
for arm in hbase flow;do
  git clone -q --local --no-checkout "$repo" "verify-$arm"
  (
    cd "verify-$arm"
    git checkout -q --detach f8528fa4f3557bde7b89352c5254baedbc622367
    d=crates/nazo-state-server/src
    if [ "$arm" = flow ];then
      git apply --index "$data/j4/flow.diff"
      git apply --include="$d/diagnostics/counter_tests.rs" "$data/j3/bank.diff"
      test "$(git hash-object "$d/diagnostics/counter_tests.rs")" = a2ed693bf34c84349a44063df564aa2e53897524
      sed -i '/^mod cpu;$/i #[cfg(test)]\nmod counter_tests;' "$d/diagnostics.rs"
    fi
    mkdir -p "$d/embedded"
    git -C "$repo" show "4cdd516335971a297733afa012cf5bff8359267e:$d/embedded/argv_tests.rs" >"$d/embedded/argv_tests.rs"
    test "$(git hash-object "$d/embedded/argv_tests.rs")" = 2cd947f77b09c073b130d1a31203dc91b98fba6a
    printf '\n#[cfg(test)]\nmod argv_tests;\n' >>"$d/embedded.rs"
    cargo test --locked -j6 -p nazo-state-server --lib -- embedded::argv_tests diagnostics::counter_tests --test-threads=1
  )
done
(cd flow
 cargo clippy --locked -j5 -p nazo-state-server --all-targets --all-features -- -D warnings
 cargo check --locked -j5 -p nazo-state-server --no-default-features --all-targets
)
