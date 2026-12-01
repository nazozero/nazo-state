#!/bin/sh
set -eu
# Pass an existing checkout and a new, empty build directory.
repo=$1
build=$2
mkdir "$build"
git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -xf - -C "$build"
mkdir -p "$build/examples"
cp "$(dirname "$0")/control.rs" "$build/examples/control.rs"
cargo build --manifest-path "$build/Cargo.toml" --example control --locked --offline --release --features persistence
