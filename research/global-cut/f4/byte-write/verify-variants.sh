#!/bin/sh
# Clean isolated builds, including diagnostic executables, for each successive patch set.
set -eu
root=$(cd "$1" && pwd)
s=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
cc -Wall -Werror -shared -fPIC "$s/pause.c" -ldl -o "$out/pause.so"
for variant in ready ready-reserve direct direct-reserve; do
    b="$out/$variant"
    mkdir "$b"
    tar xf "$root/base.tar" -C "$b"
    (cd "$b" && git apply "$s/byte-put.patch" && git apply "$s/bounded-batch.patch" && git apply "$s/producer-frame.patch")
    case "$variant" in direct*) (cd "$b" && git apply "$s/direct-commit.patch");; esac
    case "$variant" in *reserve) (cd "$b" && git apply "$s/byte-reserve.patch");; esac
    mkdir -p "$b/examples"
    cp "$s/alloc.rs" "$s/prefix.rs" "$s/cross.rs" "$b/examples/"
    (cd "$b" && cargo build --locked --offline --release --features fixed-clock --example alloc --example prefix --example cross) >/dev/null
    exe="$b/target/release/examples"
    for size in 64 4096; do
        printf '%s ' "$variant"
        "$exe/alloc" "$out/$variant-$size" "$size"
    done
    printf '%s ' "$variant"
    PREFIX_ARM="$out/$variant-flag" PREFIX_ENTERED="$out/$variant-entered" LD_PRELOAD="$out/pause.so" "$exe/prefix" "$out/$variant-prefix"
    printf '%s ' "$variant"
    "$exe/cross" "$out/$variant-format"
    sha256sum "$exe/alloc" "$exe/prefix" "$exe/cross"
done
