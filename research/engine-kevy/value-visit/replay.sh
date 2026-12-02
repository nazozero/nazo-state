#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(git rev-parse --show-toplevel)
out=${1:?new working directory}
mkdir "$out"
out=$(cd "$out" && pwd)
mkdir "$out/source"
git -C "$root" archive 63c27c6d | tar -x -C "$out/source"
prior="$root/research/native-read-path"
python3 "$prior/prepare.py" "$out/source"
python3 "$prior/prepare_solo.py" "$out/source"
git -C "$root" show 63c27c6d:src/store.rs > "$out/source/src/store.rs"
python3 "$here/prepare.py" "$out/source"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$out/target}
taskset -c 0,1 cargo +1.100.0 build -j2 --locked --release --manifest-path "$out/source/acceptance/Cargo.toml" --bin native-read
taskset -c 0,1,2,3 python3 "$here/run.py" "$CARGO_TARGET_DIR/release/native-read" "$out/results"
