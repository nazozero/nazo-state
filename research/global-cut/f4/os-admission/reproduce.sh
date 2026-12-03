#!/bin/sh
set -eu
if [ "$#" -ne 2 ]; then echo "Usage: sh reproduce.sh EMPTY_OUTPUT EXISTING_SCRATCH" >&2; exit 2; fi
out=$(realpath -m "$1")
scratch=$(realpath "$2")
mkdir -p "$out"
study=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$study" rev-parse --show-toplevel)
work=$(mktemp -d "$scratch/os-admission-build-XXXXXXXX")
trap 'rm -rf "$work"' EXIT
base=a71b8e24aa00e77483b4b4c892ed1c61488ed436
git -C "$repo" archive "$base" Cargo.toml Cargo.lock src crates research/global-cut/Cargo.toml research/global-cut/engine | tar -x -C "$work"
crate="$work/research/os-admission"
mkdir -p "$crate"
cp "$study"/Cargo.toml "$study"/Cargo.lock "$study"/controls.sh "$crate/"
cp -r "$study"/src "$study"/tests "$crate/"
cd "$crate"
cargo build --locked --release
bin="$crate/target/release/os-admission-control"
python3 "$study/run.py" --binary "$bin" --scratch "$scratch" --out "$out"
python3 "$study/reduce.py" "$out"
sh controls.sh > "$out/eio.txt" 2>&1
sh "$study/stage-damage.sh" "$bin" "$scratch" > "$out/stage-damage.txt" 2>&1
