#!/usr/bin/env bash
set -euo pipefail
# Usage: bash build.sh <nazo-state Git checkout> <empty build directory>
source_dir=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$1" && pwd)
build=$(mkdir -p "$2" && cd "$2" && pwd)
pin=af3f425c13d345e168eddb91dec60ee53baee237
[[ ! -e "$build/Cargo.toml" ]]
git -C "$repo" archive "$pin" Cargo.toml Cargo.lock src acceptance/Cargo.toml acceptance/Cargo.lock | tar -x -C "$build"
cp "$source_dir/restart.rs" "$build/acceptance/restart.rs"
cat >> "$build/acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "u51-restart"
path = "restart.rs"
TOML
cargo +1.100.0 build --locked --release --bin u51-restart --manifest-path "$build/acceptance/Cargo.toml"
