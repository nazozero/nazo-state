#!/bin/sh
set -eu
root=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
mkdir -p "$root/base/examples"
cp "$src/fault_control.rs" "$root/base/examples/fault_control.rs"
cc -Wall -Werror -shared -fPIC "$src/inject.c" -ldl -o "$out/inject.so"
(cd "$root/base" && CARGO_TARGET_DIR="$root/target" cargo build --offline --locked --release --features fixed-clock --example fault_control)
for mode in short space eio; do
  BYTE_FAULT_ARM="$out/flag" BYTE_FAULT_MODE="$mode" LD_PRELOAD="$out/inject.so" "$root/target/release/examples/fault_control" "$out/$mode"
done
