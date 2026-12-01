#!/usr/bin/env bash
set -euo pipefail
target=$1
out=$2
where=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
opts=()
while IFS= read -r dep; do
    opts+=(-L "dependency=$dep")
done < <(find "$target/release/build" -type d -name out | sort -u)
rustc +1.100.0 --edition 2024 "$where/probe.rs" --extern "nazo_state=$target/release/libnazo_state.rlib" "${opts[@]}" -o "$out/probe"
cc -O2 -Wall -Wextra -Werror -shared -fPIC "$where/realtime.c" -ldl -o "$out/realtime.so"
