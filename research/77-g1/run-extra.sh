#!/bin/bash
set -eu
receipt=$(realpath "$1")
release=$(realpath "$2")
data=$(realpath "$3")
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
lib=$(find "$release" -name 'libnazo_state-*.rlib' -print -quit)
serde=$(find "$release" -name 'libserde-*.rlib' -print -quit)
deps=()
while IFS= read -r path; do deps+=(-L "dependency=$path"); done < <(find "$release" -type f \( -name '*.rlib' -o -name '*.so' \) -printf '%h\n' | sort -u)
for file in core-audit/eq_unwind sync-concurrency/sync_atomicity; do
    rustc +1.100.0 --edition=2024 -C opt-level=2 "$receipt/$file.rs" "${deps[@]}" --extern "nazo_state=$lib" --extern "serde=$serde" -o "$out/driver"
    sha256sum "$receipt/$file.rs" "$out/driver"
    "$out/driver" "$data"
done
