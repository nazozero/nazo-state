#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
a="$1"
libs="$a/target/debug/build"
rustc --edition=2024 edge.rs $(find "$libs" -name out -type d -printf '-Ldependency=%p\n' |sort -u) \
    --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib'|head -1)" \
    --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o bin/"edge-$a"
sha256sum edge.rs "bin/edge-$a" "$libs"/nazo-state/*/out/libnazo_state-*.rlib >out/"edge-$a.id"
for i in 0 1 2;do "bin/edge-$a" "$i";done |tee out/"edge-$a.jsonl"
