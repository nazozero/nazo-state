#!/bin/sh
set -eu
cd /work/atomic82
for arm in "$@"; do
  case $arm in
    baseline|parent|candidate|cumulative_baseline) ;;
    *) printf 'unexpected arm %s\n' "$arm" >&2; exit 1 ;;
  esac
  git get-tar-commit-id < "$arm.tar"
  mkdir -p "$arm"
  tar -xf "$arm.tar" -C "$arm"
  CARGO_TARGET_DIR="/work/atomic82/build-$arm" cargo +1.100.0 build --locked -j 4 --release \
    --manifest-path "$arm/Cargo.toml" -p nazo-state-server > "build-$arm.log" 2>&1
  sha256sum "$arm.tar" "$arm/Cargo.lock" "build-$arm/release/nazo-state-server"
done

