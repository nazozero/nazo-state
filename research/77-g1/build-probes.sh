#!/bin/bash
set -eu
src=$(cd "$(dirname "$0")" && pwd)
release=$(realpath "$1")
out=$(realpath "$2")
deps=()
while IFS= read -r path; do deps+=(-L "dependency=$path"); done < <(find "$release" -type f \( -name '*.rlib' -o -name '*.so' \) -printf '%h\n' | sort -u)
native=$(find "$release" -name 'libnazo_state-*.rlib' -print -quit)
serde=$(find "$release" -name 'libserde-*.rlib' -print -quit)
for probe in native resource; do
  rustc +1.100.0 --edition=2024 -C opt-level=2 "$src/$probe.rs" "${deps[@]}" --extern "nazo_state=$native" --extern "serde=$serde" -o "$out/$probe"
done
cc -std=c11 -O2 -fPIC -shared -Wall -Wextra -Werror "$src/wire_gate.c" -o "$out/gate.so"
