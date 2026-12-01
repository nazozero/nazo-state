#!/usr/bin/env bash
# Run after build-reclaim.sh, with the same output directory.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(cd "$1" && pwd)
cd "$out/src/acceptance"
mkdir -p origin
python3 "$here/make-origin.py" reclaim/main.rs origin/main.rs
if ! grep -q 'name="getdel-origin"' Cargo.toml; then
cat >> Cargo.toml <<'TOML'

[[bin]]
name="getdel-origin"
path="origin/main.rs"
TOML
fi
cargo +1.100.0 build --offline --locked --release --bin getdel-origin --target-dir "$out/target"
cp "$out/target/release/getdel-origin" "$out/origin-stock"
