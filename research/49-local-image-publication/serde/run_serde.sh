#!/bin/sh
# Usage: run_serde.sh BASELINE_GIT CORRECTED_PATCH EMPTY_WORKDIR
set -eu
repo=$1
patch=$2
work=$3
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
mkdir -p "$work/src"
git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -x -C "$work/src"
(cd "$work/src" && git apply "$patch")
mkdir -p "$work/src/examples"
cp "$here/serde.rs" "$work/src/examples/serde_replay49.rs"
cargo run --offline --locked --features persistence --manifest-path "$work/src/Cargo.toml" --example serde_replay49 -- "$work/data"
