#!/usr/bin/env bash
set -euo pipefail
repo=$(realpath "${1:?repository}")
sha=${2:?frozen commit}
out=$(realpath -m "${3:?fresh build directory}")
target=$(realpath -m "${4:?scratch target}")
tools_dir=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$(dirname "$out")" "$(dirname "$target")"
mkdir "$out" "$target"
mkdir "$out/src"
git -C "$repo" archive "$sha" Cargo.toml Cargo.lock README.md rust-toolchain.toml src crates | tar -xf - -C "$out/src"
mkdir "$out/src/examples"
cp "$tools_dir"/sync/sync_cost.rs "$tools_dir"/lifecycle/delete_trace.rs "$out/src/examples"
export CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="$target"
flock /tmp/nazo-state-round5-timing.lock taskset -c 4 cargo +1.100.0 build --manifest-path "$out/src/Cargo.toml" --locked --release --features persistence --examples -j1
cp "$target/release/examples/sync_cost" "$target/release/examples/delete_trace" "$out"
for api in dynamic static; do
    "$out/delete_trace" "$api" > "$out/delete-$api.csv"
done
sha256sum "$out/sync_cost" "$out/delete_trace"
