#!/usr/bin/env bash
# Use the scratch created by replay-current.sh ... j5 so the timed release trees stay clean.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")/.." && pwd)
cd "$2"
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_TARGET_DIR="$PWD/verify-active" CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
for a in neat awake;do
    git clone -q --local --no-checkout "$repo" "verify-$a"
    (
        cd "verify-$a"
        git checkout -q --detach f8528fa4f3557bde7b89352c5254baedbc622367
        git apply --index "$tools/j5/$a.diff"
        test "$(git write-tree)" = "$(git -C "../$a" write-tree)"
        src=crates/nazo-state-server/src/client/tracking
        mkdir -p "$src"
        git -C "$repo" show "923121d7962897662a1bc5ec5eed69cb828d9261:$src/read_tests.rs" >"$src/read_tests.rs"
        test "$(git hash-object "$src/read_tests.rs")" = 71f612678530ad954786e8ca1440fe47ef5883a5
        printf '\n#[cfg(test)]\nmod read_tests;\n' >>"$src.rs"
        cargo test --locked -j4 -p nazo-state-server --lib -- client::tracking:: --test-threads=1
        cargo test --locked -j4 -p nazo-state-server --lib --no-default-features -- client::tracking:: --test-threads=1
    )
done
for a in awake leanlog grain; do
    (
        cd "$a"
        cargo clippy -j4 --locked --all-targets --all-features -p nazo-state-server -- -D warnings
        cargo check -j4 --locked --all-targets --no-default-features -p nazo-state-server
    )
done
