#!/usr/bin/env bash
# REPO REV ARM WORK -- the same absolute build directory is used for both arms.
set -euo pipefail
repo=$(realpath "$1")
ref=$2
arm=$3
work=$(mkdir -p "$4" && realpath "$4")
mkdir -p "$work/bin" "$work/driver" "$work/receipts"
if [[ -e "$work/bin/$arm.server" || -e "$work/bin/$arm.embedded" ]]; then
  echo "Choose a new arm name to preserve an existing binary" >&2
  exit 2
fi
product=(Cargo.lock Cargo.toml rust-toolchain.toml src crates README.md)
stage=$(mktemp -d "$work/checkout.XXXXXXXX")
git -C "$repo" archive "$ref" "${product[@]}" | tar -x -C "$stage"
if [[ -d "$work/src" ]]; then mv "$work/src" "$stage.previous"; fi
mv "$stage" "$work/src"
# Cargo uses mtimes for path dependencies. A retained old commit timestamp can
# otherwise skip changed sources when switching commits in the same directory.
find "$work/src" -type f -exec touch {} +
cp -R "$repo"/research/encoded-engine/continuation/evidence/adoption/embedded/driver/. "$work/driver/"
python3 - "$work/driver/Cargo.toml" "$work/src" <<'PY'
import json,sys
from pathlib import Path
p=Path(sys.argv[1])
s=p.read_text()
old='path="/home/agent/ns133-report"'
assert s.count(old)==1
p.write_text(s.replace(old,'path='+json.dumps(sys.argv[2])))
PY
git -C "$repo" ls-tree "$ref" "${product[@]}" > "$work/receipts/$arm.trees"
rustc -Vv > "$work/receipts/rustc.txt"
(
export CARGO_INCREMENTAL=0
CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release --locked -p nazo-state-server \
  --manifest-path "$work/src/Cargo.toml" --target-dir "$work/server-target"
cargo build --release --locked --manifest-path "$work/driver/Cargo.toml" --target-dir "$work/embed-target"
)
cp "$work/server-target/release/nazo-state-server" "$work/bin/$arm.server"
cp "$work/embed-target/release/embedded-adoption" "$work/bin/$arm.embedded"
sha256sum "$work/bin/$arm".* > "$work/receipts/$arm.binaries.sha256"
