#!/usr/bin/env bash
# From a fresh directory containing evidence/ and an existing Git clone.
set -euo pipefail
repo=$(realpath "${1:?Pass a repository containing base, candidate and evidence refs}")
run=$(cd "$(dirname "$0")/.." && pwd)
cd "$run"
mkdir -p base candidate tools
baseline=726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
candidate=75dc6a2240a608556b527d9fc4fec6ce69036890
historical=1756e09dbb55aa1af71165dbf1ad9f0662a22722
for arm in base candidate; do
    rev=$baseline
    if [[ $arm == candidate ]]; then rev=$candidate; fi
    git -C "$repo" archive "$rev" Cargo.toml Cargo.lock src crates README.md rust-toolchain.toml acceptance | tar -x -C "$arm"
done
for f in native_panel.py observer-sha256.txt observer.patch.gz; do
    git -C "$repo" show "$historical:research/engine-kevy/$f" > "tools/$f"
done
gzip -dc tools/observer.patch.gz > tools/observer.patch
for arm in base candidate; do
    (cd "$arm" && git apply --no-index ../tools/observer.patch && cp -a acceptance bench)
done
