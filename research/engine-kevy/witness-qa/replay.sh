#!/usr/bin/env bash
set -euo pipefail
qa=$(cd "$(dirname "$0")" && pwd)
temp=${1:?new scratch directory}
mkdir "$temp"
temp=$(realpath "$temp")
src="$temp/source"
mkdir "$src"
git archive f950cc7cb8c67a755685dc4a8224ab98a52afd95 \
  Cargo.toml Cargo.lock src tests crates acceptance examples rust-toolchain.toml .gitattributes \
  | tar -x -C "$src"
export CARGO_TARGET_DIR="$temp/target"
(
  cd "$src"
  sha256sum --status -c "$qa/source-optin.sha256"
  taskset -c 0,1 cargo +1.100.0 test -j2 --release --offline --locked --all-features \
    > "$temp/tests.log" 2>&1
  cp "$qa/proof.rs" acceptance/observer/witness_audit.rs
  printf '\n[[bin]]\nname = "witness-audit"\npath = "observer/witness_audit.rs"\n' >> acceptance/Cargo.toml
  taskset -c 2,3 cargo +1.100.0 build -j2 --release --offline --locked \
    --manifest-path acceptance/Cargo.toml --features nazo-state/worker-wal --bin witness-audit
)
cc -std=c11 -Wall -Wextra -Werror -O2 -fPIC -shared "$qa/fault.c" -ldl -o "$temp/fault.so"
taskset -c 0-3 python3 "$qa/drive.py" "$CARGO_TARGET_DIR/release/witness-audit" "$temp/fault.so" "$temp/proof"
