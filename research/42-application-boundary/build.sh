#!/usr/bin/env bash
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
base=af3f425c13d345e168eddb91dec60ee53baee237
target=${1:?usage: build.sh NEW_BUILD_DIRECTORY}
mkdir "$target"
target=$(cd -- "$target" && pwd)
git -C "$repo" archive "$base" Cargo.toml Cargo.lock acceptance src rust-toolchain.toml | tar -x -C "$target"
mkdir "$target/acceptance/app42"
cp "$here"/harness/*.rs "$target/acceptance/app42/"
cat >>"$target/acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "app42"
path = "app42/main.rs"
TOML
cargo +1.100.0 build --release --locked --manifest-path "$target/acceptance/Cargo.toml" --bin app42 --target-dir "$target/target"
sha256sum "$target/target/release/app42"
