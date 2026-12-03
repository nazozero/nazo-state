#!/bin/sh
set -eu
if [ "$#" -ne 3 ]; then
  echo "Usage: sh reproduce.sh FROZEN_OS_ADMISSION_DIR EXISTING_SCRATCH NEW_OUTPUT" >&2; exit 2
fi
study=$(realpath "$1"); scratch=$(realpath "$2"); out=$(realpath -m "$3")
mkdir "$out"
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$study" rev-parse --show-toplevel)
work=$(mktemp -d "$scratch/nazo-stage-recheck-build-XXXXXX")
trap 'rm -rf "$work"' EXIT
git -C "$repo" archive a71b8e24aa00e77483b4b4c892ed1c61488ed436 Cargo.toml Cargo.lock src crates research/global-cut/Cargo.toml research/global-cut/engine | tar -x -C "$work"
orig="$work/research/os-admission"; fixed="$work/research/os-admission-strict"
fork="$work/research/kevy-persist-strict"
mkdir "$orig" "$fixed"
for dest in "$orig" "$fixed"; do
  cp "$study"/Cargo.toml "$study"/Cargo.lock "$study"/controls.sh "$dest/"
  cp -r "$study"/src "$study"/tests "$dest/"
done
cd "$orig"
cargo build --release --locked
cargo metadata --locked --format-version 1 > "$work/metadata.json"
upstream=$(python3 -c 'import json,sys;from pathlib import Path; p,=[p for p in json.load(open(sys.argv[1]))["packages"] if p["name"]=="kevy-persist" and p["version"]=="7.0.0"]; print(Path(p["manifest_path"]).parent)' "$work/metadata.json")
cp -r "$upstream" "$fork"
cd "$fork"
printf '%s  %s\n' 4b53c39f80e2077662a7bb683ff0029e8eabc7e0a690e1e98c966440846c28f2 src/aof_stage.rs | sha256sum -c -
patch --batch -p1 < "$here/stage-recovery.patch"
cd "$fixed"
sed -i 's|^kevy-persist = "=7.0.0"$|kevy-persist = {path = "../kevy-persist-strict"}|' Cargo.toml
cargo build --release --offline
original_bin="$orig/target/release/os-admission-control"
fixed_bin="$fixed/target/release/os-admission-control"
sh "$here/check.sh" "$original_bin" "$fixed_bin" "$scratch" > "$out/check.txt" 2>&1
sh controls.sh > "$out/eio.txt" 2>&1
{
  sha256sum "$original_bin" "$fixed_bin" "$upstream/src/aof_stage.rs" "$fork/src/aof_stage.rs" "$orig/src/hybrid.rs" "$fixed/src/hybrid.rs"
  cargo tree --locked --offline -p kevy-embedded | grep kevy-persist
  cargo tree --locked --offline --depth 1 | grep kevy-persist
  rustc -V
} > "$out/identity.txt"
