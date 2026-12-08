#!/usr/bin/env bash
# Build original and alternative on the same immutable source tree. Linux, Rust 1.100.
set -euo pipefail
study=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$study" rev-parse --show-toplevel)
mkdir -p "$1"
out=$(cd "$1" && pwd)
temp=$(mktemp -d)
work="$temp/tree"
git -C "$repo" worktree add --quiet --detach "$work" 14851df222f968d3a28d2e65f2cdbf646b3de6f4
trap 'git -C "$repo" worktree remove --force "$work"; rmdir "$temp"' EXIT
cp "$study/probe.rs" "$work/examples/mechanism_reopen.rs"

build() {
    export CARGO_TARGET_DIR="$out/target-$1"
    cargo build --locked --release --manifest-path "$work/Cargo.toml" --features fixed-clock --example mechanism_reopen
    cp "$CARGO_TARGET_DIR/release/examples/mechanism_reopen" "$out/$1"
}
build original
git -C "$work" apply "$study/recovery.patch"
build candidate
if [ "${CHECK_REPLAY:-0}" = 1 ]; then
    NAZO_REPLAY_STUDY=borrow-slots cargo test --locked --manifest-path "$work/Cargo.toml" -p nazo-state --features fixed-clock --lib --tests
fi
