#!/bin/sh
# Use a checkout containing this research revision and the production pin.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
out=${1:?new absolute output directory on an ordinary filesystem}
case $out in /*) ;; *) echo 'use an absolute output path' >&2; exit 2;; esac
base=af3f425c13d345e168eddb91dec60ee53baee237
mkdir "$out"
mkdir "$out/src"
git -C "$repo" archive -o "$out/source.tar" "$base" Cargo.toml Cargo.lock rust-toolchain.toml README.md src
tar -xf "$out/source.tar" -C "$out/src"
mkdir "$out/src/examples"
for probe in history collision key_identity resource_order recovery_cost; do
    cp "$here/$probe.rs" "$out/src/examples/$probe.rs"
done
rustc -Vv > "$out/rustc.txt"
grep -q '^release: 1\.100\.0$' "$out/rustc.txt"
export CARGO_TARGET_DIR="$out/target"
cargo build --manifest-path "$out/src/Cargo.toml" --locked --release --features persistence --examples
bin="$CARGO_TARGET_DIR/release/examples"
"$bin/history" > "$out/history.tsv"
"$bin/collision" "$here/../49-local-image-publication/serde/images" "$out/collision" > "$out/collision.txt"
"$bin/key_identity" "$out/key-identity" > "$out/key_identity.txt"
"$bin/resource_order" "$out/resource-order" > "$out/resource_order.txt"
python3 "$here/measure.py" "$bin/recovery_cost" "$out/cost" > "$out/cost.json"
sha256sum "$bin/collision" "$bin/history" "$bin/key_identity" "$bin/resource_order" "$bin/recovery_cost" > "$out/elf.sha256"
