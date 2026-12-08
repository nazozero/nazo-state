#!/usr/bin/env bash
set -euo pipefail
study=$(cd "$(dirname "$0")" && pwd)
repo=${2:-$(git -C "$study" rev-parse --show-toplevel)}
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
git -C "$repo" worktree add --quiet --detach "$work/source" 9adddd0c39ce608e2e2b90dc70ddbcd242be2580
trap 'git -C "$repo" worktree remove --force "$work/source"; rmdir "$work"' EXIT
cp "$study/probe.rs" "$work/source/examples/mechanism_reopen.rs"
build() {
    CARGO_TARGET_DIR="$out/target-$1" cargo build --locked --manifest-path "$work/source/Cargo.toml" --release --features fixed-clock --example mechanism_reopen
    cp "$out/target-$1/release/examples/mechanism_reopen" "$out/$1"
}
build original
git -C "$work/source" apply "$study/study.patch"
build candidate
