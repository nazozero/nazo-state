#!/bin/sh
# Rebuild both codec ELFs on Linux from the unmodified production source.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "${1:?usage: build.sh REPO NEW_BUILD_DIR}" && pwd)
mkdir "${2:?provide an unused build directory}"
out=$(cd "$2" && pwd)
git -C "$repo" archive a71b8e24aa00e77483b4b4c892ed1c61488ed436 Cargo.toml Cargo.lock rust-toolchain.toml src crates > "$out/base.tar"
mkdir "$out/base"
tar xf "$out/base.tar" -C "$out/base"
cp "$here/../bench/drivers/build.py" "$here/../bench/drivers/bench.rs" "$here/adapter.rs" "$here/panel.py" "$here/batch-panel.py" "$out/"
cd "$out/base"
git apply "$here/byte-put.patch"
cd "$out"
python3 build.py base adapter.rs codec --target-dir target --package nazo-state --features fixed-clock
mkdir -p base/examples
cp "$here/cross.rs" base/examples/byte_cross.rs
(cd base && CARGO_TARGET_DIR="$out/target" cargo run --locked --release --features fixed-clock --example byte_cross -- "$out/format-codec")
(cd base && git apply "$here/bounded-batch.patch")
python3 build.py base adapter.rs batch --target-dir target --package nazo-state --features fixed-clock
(cd base && CARGO_TARGET_DIR="$out/target" cargo run --locked --release --features fixed-clock --example byte_cross -- "$out/format-batch")
sha256sum codec batch
