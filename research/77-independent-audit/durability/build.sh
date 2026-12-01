#!/bin/bash
set -eu
# Usage: build.sh FROZEN_CHECKOUT EMPTY_BUILD_DIRECTORY
root=$(realpath "$1")
out=$(realpath -m "$2")
sources=$(cd "$(dirname "$0")" && pwd)
test "$(git -C "$root" rev-parse HEAD)" = ce9613752e4dcde5eaca050302e612e53300a7e2
git -C "$root" diff --quiet HEAD --
mkdir -p "$out"
(cd "$root"; CARGO_INCREMENTAL=0 cargo +1.100.0 build --release --locked --offline -p nazo-state --features persistence,fixed-clock --target-dir "$out/target")
release="$out/target/release"
deps=()
while IFS= read -r path; do deps+=(-L "dependency=$path"); done < <(find "$release" -type f \( -name '*.rlib' -o -name '*.so' \) -printf '%h\n' | sort -u)
serde=$(find "$release" -name 'libserde-*.rlib' | head -1)
rustc +1.100.0 --edition=2024 -C opt-level=3 "$sources/probe.rs" "${deps[@]}" --extern "nazo_state=$release/libnazo_state.rlib" --extern "serde=$serde" -o "$out/probe"
cc -std=c11 -O2 -shared -fPIC -Wall -Wextra -Werror "$sources/gates.c" -o "$out/gates.so"
rustc +1.100.0 -vV
sha256sum "$root/Cargo.lock" "$release/libnazo_state.rlib" "$out/probe" "$out/gates.so"
