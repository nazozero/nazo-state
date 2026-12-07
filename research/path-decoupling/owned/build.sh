#!/usr/bin/env bash
set -eu
if [ "$#" -ne 3 ]; then
  echo "usage: build.sh BASELINE_TREE CANDIDATE_TREE OUTPUT_DIR" >&2
  exit 2
fi
driver=$(realpath "$(dirname "$0")/probe.rs")
output=$(mkdir -p "$3" && realpath "$3")
for label in base candidate; do
  if [ "$label" = base ]; then tree=$(realpath "$1"); else tree=$(realpath "$2"); fi
  project="$output/$label"
  mkdir -p "$project/src"
  cp "$driver" "$project/src/main.rs"
  cp "$tree/Cargo.lock" "$project/Cargo.lock"
  cat > "$project/Cargo.toml" <<TOML
[package]
name = "owned-probe"
version = "0.1.0"
edition = "2024"
[dependencies]
nazo-state = { path = "$tree" }
[profile.release]
debug = 1
lto = "thin"
codegen-units = 1
TOML
  cargo build --release --manifest-path "$project/Cargo.toml"
  cp "$project/target/release/owned-probe" "$output/probe-$label"
done
