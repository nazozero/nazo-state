#!/usr/bin/env bash
set -euo pipefail
repo=$(realpath "${1:?Git repository with all three commits}")
out=$(realpath -m "${2:?new build directory}")
candidate=${3:-75dc6a2240a608556b527d9fc4fec6ce69036890}
case "$candidate" in
  75dc6a2240a608556b527d9fc4fec6ce69036890|22eaa49923faa7a34523a95a8ee98c4964da17a1) ;;
  *) echo "Use the measured sweep or batch revision" >&2; exit 2 ;;
esac
mkdir "$out"
[[ $(rustc --version) == "rustc 1.100.0 "* ]]
[[ $(cargo --version) == "cargo 1.100.0 "* ]]
for arm in base sweep; do
  case "$arm" in
    base) ref=726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63 ;;
    sweep) ref=$candidate ;;
  esac
  dir="$out/$arm"
  mkdir -p "$dir/src/examples"
  git -C "$repo" archive "$ref" src crates Cargo.toml Cargo.lock README.md rust-toolchain.toml | tar -xf - -C "$dir/src"
  git -C "$repo" show 720036c53340fba254305dccbda3e878772e297b:docs/convergence/21102/evidence/sync/sync_cost.rs > "$dir/src/examples/sync_cost.rs"
  sha256sum "$dir/src/examples/sync_cost.rs" "$dir/src/Cargo.lock"
  CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$dir/target" flock /tmp/f21401-public-timing.lock cargo build --manifest-path "$dir/src/Cargo.toml" --locked --offline --release --features persistence --example sync_cost -j2
  sha256sum "$dir/target/release/examples/sync_cost"
done
