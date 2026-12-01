#!/bin/sh
set -eu
export RUSTUP_TOOLCHAIN=1.100.0
rustc --version | grep -E '^rustc 1\.100\.0 ' >/dev/null
repo=$1
dest=$2
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
mkdir -p "$dest"
for arm in baseline candidate; do
  mkdir "$dest/$arm"
  git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -x -C "$dest/$arm"
  if [ "$arm" = candidate ]; then
    (cd "$dest/$arm" && git apply "$here/checkpoint.patch")
  fi
  mkdir -p "$dest/$arm/examples"
  cp "$here/driver.rs" "$dest/$arm/examples/checkpoint49.rs"
  cargo build --manifest-path "$dest/$arm/Cargo.toml" --offline --locked --release --features persistence --example checkpoint49
  cp "$dest/$arm/target/release/examples/checkpoint49" "$dest/$arm-bin"
done
