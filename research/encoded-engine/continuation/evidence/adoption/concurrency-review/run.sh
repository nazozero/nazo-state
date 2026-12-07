#!/usr/bin/env bash
set -euo pipefail
# Run inside a nazo-state checkout, with the repository toolchain on PATH.
# REPO and NAZO_RLIB may instead select an existing checkout and release build.
repo=${REPO:-$(git rev-parse --show-toplevel)}
evidence=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
if [[ -z ${NAZO_RLIB:-} ]]; then
    cargo build --manifest-path "$repo/Cargo.toml" --locked --release --features fixed-clock --target-dir "$out/target"
    NAZO_RLIB="$out/target/release/libnazo_state.rlib"
fi
python3 - "$repo" "$evidence" "$out" "$NAZO_RLIB" <<'PY'
import sys
from pathlib import Path
repo, evidence, out, rlib = map(Path, sys.argv[1:])
sys.path.insert(0, str(repo/'research/encoded-engine/persistence'))
from compile_bench import build
build(evidence/'atomic_field_checkpoint.rs', out/'atomic_field_checkpoint', rlib, False)
PY
mkdir -p "$out/db"
"$out/atomic_field_checkpoint" "$out/db"
