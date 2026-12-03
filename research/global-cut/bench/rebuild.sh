#!/bin/sh
# Run from the receipt package. Requires Linux, Rust 1.100.0, Python 3.11+, Cargo registry and the named #103 Git checkout.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$1
build=$2
mkdir "$build"
build=$(cd "$build" && pwd)
mkdir "$build/base" "$build/candidate"
git -C "$repo" archive 01c36528618a3817bb197fa0c01ea4b22ef64f55 | tar -x -C "$build/base"
git -C "$repo" archive 01c36528618a3817bb197fa0c01ea4b22ef64f55 | tar -x -C "$build/candidate"
tar -xf "$here/final/combined-src.tar" -C "$build/candidate"
python3 "$here/build.py" "$build/base" "$here/local.rs" "$build/local" --target-dir "$build/t-local" --package nazo-shard-persistence --features ''
python3 "$here/build.py" "$build/candidate" "$here/combined.rs" "$build/combined" --target-dir "$build/t-combined" --package nazo-shard-persistence --features ''
mkdir "$build/epoch-source"
git -C "$repo" archive b0aa63dedec3a0f771068409bdd62b66abe948e0 | tar -x -C "$build/epoch-source"
python3 "$here/build.py" "$build/epoch-source/research/epoch-image" "$here/epoch.rs" "$build/epoch" --target-dir "$build/t-epoch" --package nazo-epoch-image --features ''
for arm in aof_fence aof_snapshot; do
    python3 "$here/build.py" "$here/kevy" "$here/$arm.rs" "$build/$arm" --target-dir "$build/t-kevy" --package paired-kevy --features ''
done
cp "$here/panel.py" "$here/final/narrow.py" "$build/"
printf '%s\n' "Run python3 $build/panel.py 0js (or 78t / bad for the other order offsets)."
