#!/usr/bin/env bash
set -euo pipefail
repo=$(realpath "${1:?Pass the frozen checkout}")
proof=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
target=${TARGET_DIR:-$scratch/target}
trap 'rm -rf "$scratch"' EXIT
test "$(git -C "$repo" rev-parse HEAD)" = c0e4b1f21f1eb214c9b0a956e886fdca0f468d61
git -C "$repo" diff --quiet HEAD -- src Cargo.toml Cargo.lock
cargo +1.100.0 build -j1 --offline --locked --no-default-features --lib --manifest-path "$repo/Cargo.toml" --target-dir "$target"
args=()
for path in "$target/debug/deps" "$target/debug/build/"*/*/out; do
    if [[ -d $path ]]; then
        args+=(-L "dependency=$path")
    fi
done
rustc +1.100.0 --edition 2024 "$proof/eq_unwind.rs" --extern "nazo_state=$target/debug/libnazo_state.rlib" "${args[@]}" -o "$scratch/probe"
"$scratch/probe"
