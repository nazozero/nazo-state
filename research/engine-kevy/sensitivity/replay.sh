#!/usr/bin/env bash
set -euo pipefail
study=$(cd "$(dirname "$0")" && pwd)
repo=$(git rev-parse --show-toplevel)
root=${1:?new stage directory}
mkdir "$root"
root=$(realpath "$root")
mask=${2:-10,12,14,16,18}

for arm in base final1; do
  case "$arm" in
    base) sha=726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 ;;
    final1) sha=63c27c6d0ec4bc9d240355889f85066121b46ede ;;
  esac
  mkdir "$root/$arm"
  git -C "$repo" archive "$sha" | tar -x -C "$root/$arm"
  (
    cd "$root/$arm"
    export CARGO_TARGET_DIR="$root/$arm/target"
    taskset -c "$mask" cargo +1.100.0 build -j2 --release --locked --offline \
      --manifest-path acceptance/Cargo.toml --bin acceptance-closed
    cp "$CARGO_TARGET_DIR/release/acceptance-closed" "$root/$arm-accept"
  )
done
cp "$study/evidence/native_panel.py" "$root/native_panel.py"
taskset -c "$mask" python3 "$study/sensitivity.py" freeze "$root" "$root/out" --mask "$mask"
taskset -c "$mask" python3 "$study/sensitivity.py" run "$root" "$root/out"
python3 "$study/summarize.py" "$root/out"
