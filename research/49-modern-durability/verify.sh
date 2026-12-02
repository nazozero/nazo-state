#!/bin/sh
set -eu
cd "$(dirname "$0")"
compiler=${RUSTC:-rustc}
version=$("$compiler" -V)
case "$version" in
    "rustc 1.100.0 "*) ;;
    *) echo "Expected Rust 1.100.0, found $version" >&2; exit 1 ;;
esac
sha256sum -c SHA256SUMS
scratch_dir=$(mktemp -d)
trap 'rm -rf "$scratch_dir"' EXIT HUP INT TERM
for pair in 'cut_model cut-receipt.tsv' 'open_model open-receipt.txt' 'batch_model batch-receipt.txt' 'ttl_model ttl-receipt.txt' 'physical_alias physical-alias-receipt.txt'; do
    set -- $pair
    "$compiler" --edition=2024 -O -D warnings "$1.rs" -o "$scratch_dir/$1"
    "$scratch_dir/$1" > "$scratch_dir/$2"
    diff -u "$2" "$scratch_dir/$2"
done
