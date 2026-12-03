#!/usr/bin/env bash
# Linux validation. Fresh directory to keep prior experiments and evidence intact.
set -euo pipefail
stage=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
echo "Research build: $work"
base=f02191bd7e0bc0395b4c1701b1fb4c6f7b8408c0
mkdir -p "$work/clean/prod"
if [[ -n ${BASE_ARCHIVE:-} ]]; then
  tar xf "$BASE_ARCHIVE" -C "$work/clean/prod"
else
  git -C "$stage" archive "$base" | tar xf - -C "$work/clean/prod"
fi
(
  cd "$work/clean/prod"
  git apply --no-index "$stage/snapshot.patch"
  sha256sum -c "$stage/snapshot.sha256"
)
cp -R "$stage/models/epoch-bounded" "$work/epoch-bounded"
cargo +1.100.0 test --locked --release --manifest-path "$work/epoch-bounded/Cargo.toml"
for suite in epoch-oracle publish shard-log; do
  PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s "$stage/models/$suite" -p 'test_*.py'
done
cargo +1.100.0 test --locked --features fixed-clock --manifest-path "$work/clean/prod/Cargo.toml" --lib --test delta_contract --test snapshot_store
cp -R "$stage/harness" "$work/harness"
# The measured manifest has extra historical bin declarations. Build the two
# archived workload drivers explicitly; use the original profile and lockfile.
cargo +1.100.0 build --locked --release --manifest-path "$work/harness/Cargo.toml" --bin saturation --bin overlap
sha256sum "$work/harness/target/release/"{saturation,overlap}
mkdir "$work/db"
ARM=prior TIMED=no KEYS=256 SHARDS=8 BYTES=64 SEED=91111 "$work/harness/target/release/saturation" "$work/db"
