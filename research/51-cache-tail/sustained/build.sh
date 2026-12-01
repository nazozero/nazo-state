#!/usr/bin/env bash
set -euo pipefail
# Usage: build.sh REPOSITORY EMPTY_BUILD_DIRECTORY
src=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$1" && pwd)
build=$(mkdir -p "$2" && cd "$2" && pwd)
pin=af3f425c13d345e168eddb91dec60ee53baee237
[[ ! -e "$build/Cargo.toml" ]]
git -C "$repo" archive "$pin" Cargo.toml Cargo.lock src acceptance/Cargo.toml acceptance/Cargo.lock | tar -x -C "$build"
cp "$src/main.rs" "$build/acceptance/sustained.rs"
cat >> "$build/acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "u51-sustained"
path = "sustained.rs"
TOML
CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo cargo +1.100.0 build --locked --release --bin u51-sustained --manifest-path "$build/acceptance/Cargo.toml"
