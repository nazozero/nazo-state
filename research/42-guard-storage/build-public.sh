#!/usr/bin/env bash
# Use the same source, dependency and link paths for both installations.
set -euo pipefail
if [ "$#" != 3 ]; then
  echo "usage: build-public.sh BASELINE_CHECKOUT CANDIDATE_CHECKOUT NEW_BUILD_DIRECTORY" >&2
  exit 2
fi
base=$(realpath "$1")
candidate=$(realpath "$2")
work=$(realpath -m "$3")
mkdir "$work"
mkdir "$work/snapshot" "$work/elf"
for label in base candidate; do
  src=$base
  if [ "$label" = candidate ]; then src=$candidate; fi
  cp -a "$src"/{src,Cargo.lock,Cargo.toml,rust-toolchain.toml} "$work/snapshot/"
  mkdir -p "$work/snapshot/acceptance"
  git -C "$src" ls-files -z acceptance | while IFS= read -r -d '' file; do
    mkdir -p "$work/snapshot/$(dirname "$file")"
    cp "$src/$file" "$work/snapshot/$file"
  done
  # Archives can contain identical or older mtimes. Force Cargo to revisit the engine.
  touch "$work/snapshot/src/lib.rs" "$work/snapshot/acceptance/closed/main.rs"
  cargo +1.100.0 build --offline --locked --release --manifest-path "$work/snapshot/acceptance/Cargo.toml" \
    --bin acceptance-closed --target-dir "$work/target" > "$work/build-$label.log" 2>&1
  cp "$work/target/release/acceptance-closed" "$work/elf/$label"
done
