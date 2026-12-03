#!/bin/sh
set -eu
base=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
# Compile the test-only module in a separate copy of the scored source.
mkdir "$out/base"
(cd "$base/base" && tar cf - Cargo.toml Cargo.lock crates src) | (cd "$out/base" && tar xf -)
cat "$here/vec_control.rs" >> "$out/base/src/journal.rs"
cc -Wall -Werror -fPIC -shared "$here/vec_fault.c" -ldl -o "$out/inject.so"
cd "$out/base"
for mode in short eio; do
    VEC_DB="$out/db-$mode" VEC_ARM="$out/arm" VEC_MODE="$mode" LD_PRELOAD="$out/inject.so" \
        CARGO_TARGET_DIR="$out/test-target" cargo test --offline --locked --features fixed-clock --lib f4_ready_short_across_two_transactions
done
