#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=${1:?new scratch directory}
mkdir "$tmp"
tmp=$(realpath "$tmp")
src="$tmp/source"
mkdir "$src"
git archive 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 | tar -x -C "$src"
cp "$here/packed.rs" "$here/relative_deadline.rs" "$src/acceptance/observer/"
sed -i '/^\[dependencies\]/a hashbrown = { version = "=0.17.2", default-features = false, features = ["inline-more"] }\nparking_lot = "=0.13.0"' \
  "$src/acceptance/Cargo.toml"
printf '\n[[bin]]\nname = "relative-deadline"\npath = "observer/relative_deadline.rs"\n' >> "$src/acceptance/Cargo.toml"
cp "$here/evidence/Cargo.lock" "$src/acceptance/Cargo.lock"
export CARGO_TARGET_DIR="$tmp/target"
(
  cd "$src"
  taskset -c 0,1 cargo +1.100.0 build -j2 --release --locked --offline \
    --manifest-path acceptance/Cargo.toml --bin relative-deadline
)
bash "$here/run.sh" "$src" "$tmp/results"
python3 "$here/summarize.py" "$tmp/results"
