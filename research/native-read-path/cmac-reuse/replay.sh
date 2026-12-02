#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source_dir=${1:?new scratch directory}
mkdir "$source_dir"
source_dir=$(realpath "$source_dir")
git archive 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 > "$source_dir/base.tar"
mkdir "$source_dir/source"
tar -xf "$source_dir/base.tar" -C "$source_dir/source"
python3 "$here/../prepare.py" "$source_dir/source"
tar -xf "$source_dir/base.tar" -C "$source_dir/source" src/store.rs
python3 "$here/../prepare_cmac.py" "$source_dir/source" "$here/../keyed_cmac.rs"

caches=("${CARGO_HOME:-$HOME/.cargo}/registry/cache/"*/cmac-0.8.0.crate)
python3 "$here/prepare_reuse.py" "$source_dir/source" "${caches[0]}" "$here/reuse_key.rs"
cp "$here/evidence/Cargo.lock" "$source_dir/source/acceptance/Cargo.lock"
export CARGO_TARGET_DIR="$source_dir/target"
(
  cd "$source_dir/source"
  taskset -c 0,1 cargo +1.100.0 build -j2 --release --locked --offline \
    --manifest-path acceptance/Cargo.toml --bin native-read
)
bash "$here/run_reuse.sh" "$source_dir/source" "$source_dir/results"
python3 "$here/summarize.py" "$source_dir/results"
