#!/bin/sh
# Usage: run.sh /path/to/base/git /path/to/negative.patch /path/to/fixed.patch /new/workdir
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$1
negative=$2
fixed=$3
dest=$4
mkdir -p "$dest"
cc -std=c11 -O2 -fPIC -shared "$here/clock.c" -ldl -o "$dest/libnazo_range.so"
for arm in negative fixed; do
  mkdir -p "$dest/$arm"
  git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -x -C "$dest/$arm"
  if [ "$arm" = negative ]; then patch=$negative; else patch=$fixed; fi
  (cd "$dest/$arm" && git apply "$patch")
  mkdir -p "$dest/$arm/examples"
  cp "$here/range.rs" "$dest/$arm/examples/range49.rs"
  cargo rustc --offline --locked --features persistence --manifest-path "$dest/$arm/Cargo.toml" --example range49 -- -L "native=$dest" -l dylib=nazo_range
  LD_LIBRARY_PATH="$dest" LD_PRELOAD="$dest/libnazo_range.so" timeout 30 "${CARGO_TARGET_DIR:-$dest/$arm/target}/debug/examples/range49" "$dest/data-$arm" "$arm"
done
