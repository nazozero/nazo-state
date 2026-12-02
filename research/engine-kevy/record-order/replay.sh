#!/usr/bin/env bash
set -euo pipefail
study=$(cd "$(dirname "$0")" && pwd)
root=$(git rev-parse --show-toplevel)
out=${1:?fresh output directory}
mkdir "$out"
out=$(cd "$out" && pwd)
mkdir "$out/input"
git -C "$root" archive 63c27c6d | tar -x -C "$out/input"
gzip -dc "$study/../observer.patch.gz" | (cd "$out/input" && git apply)
cp -r "$out/input/acceptance" "$out/input/bench"
python3 "$study/prepare.py" "$out/input" "$out/paired"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$out/target}
cargo +1.100.0 build -j2 --release --offline --manifest-path "$out/paired/bench/Cargo.toml" --bin acceptance-closed
cargo +1.100.0 build --release --locked --offline --manifest-path "$out/paired/bench/Cargo.toml" --bin acceptance-closed
cp "$CARGO_TARGET_DIR/release/acceptance-closed" "$out/layout-accept"
OFFSETS_ONLY=1 "$out/layout-accept" > "$out/offsets.txt"
python3 "$study/panel.py" "$out" "$out/results"
