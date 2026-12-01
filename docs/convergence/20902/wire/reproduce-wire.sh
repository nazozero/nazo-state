#!/usr/bin/env bash
# Usage: bash reproduce-wire.sh <nazo-state repository> <fresh output root> [CPU list]
set -euo pipefail
repo=$(realpath "$1")
run=$(realpath -m "$2")
assets=$(cd "$(dirname "$0")" && pwd)
export WIRE_CPUS="${3:-7,8}"
mkdir "$run"
export WIRE_BASELINE_SOURCE="$run/baseline" WIRE_CANDIDATE_SOURCE="$run/candidate"
export WIRE_STOCK="$assets/stock" WIRE_HARNESS="$run/harness" WIRE_OUT="$run/out"
base=ce9613752e4dcde5eaca050302e612e53300a7e2
candidate=89df60b57653f0ac139e5770e752e524cf85a49d
git -C "$repo" worktree add --detach "$WIRE_BASELINE_SOURCE" "$base"
git -C "$repo" worktree add --detach "$WIRE_CANDIDATE_SOURCE" "$candidate"
mkdir "$WIRE_HARNESS"
git -C "$repo" archive "$base" Cargo.toml Cargo.lock rust-toolchain.toml README.md src crates acceptance | tar -xf - -C "$WIRE_HARNESS"
(
    cd "$WIRE_HARNESS"
    python3 "$WIRE_STOCK/patch_harness.py"
    python3 "$WIRE_STOCK/patch_fixed.py"
    CARGO_TARGET_DIR="$run/client-build" cargo +1.100.0 build --locked --release --manifest-path acceptance/Cargo.toml --bin acceptance-closed -j1
)
CARGO_TARGET_DIR="$run/base-build" cargo +1.100.0 build --locked --release --manifest-path "$WIRE_BASELINE_SOURCE/Cargo.toml" -p nazo-state-server
CARGO_TARGET_DIR="$run/candidate-build" cargo +1.100.0 build --locked --release --manifest-path "$WIRE_CANDIDATE_SOURCE/Cargo.toml" -p nazo-state-server
export WIRE_CLIENT="$run/client-build/release/acceptance-closed"
export WIRE_BASELINE_BIN="$run/base-build/release/nazo-state-server" WIRE_CANDIDATE_BIN="$run/candidate-build/release/nazo-state-server"
python3 "$assets/wire.py"
python3 "$assets/audit_wire.py" "$WIRE_OUT" --stock "$WIRE_STOCK" --verify-dir "$WIRE_HARNESS/acceptance"
