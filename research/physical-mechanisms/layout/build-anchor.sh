#!/bin/sh
# Build against a separate checkout of the stated baseline. Usage: sh build-anchor.sh CHECKOUT OUTPUT
set -eu
src=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
expected=$(CDPATH= cd -- "$1" && pwd)
out=$2
tmpdir=$(mktemp -d)
trap 'rm -rf -- "$tmpdir"' EXIT
python3 - "$expected" "$src" "$tmpdir" <<'PY'
import json, pathlib, sys
base, src, work = map(pathlib.Path, sys.argv[1:])
(work / "Cargo.toml").write_text(f'[package]\nname="layout-anchor"\nversion="0.0.0"\nedition="2024"\n[[bin]]\nname="layout-anchor"\npath={json.dumps(str(src / "bench.rs"))}\n[dependencies]\nnazo-state={{path={json.dumps(str(base))}}}\n[profile.release]\ndebug=0\n')
PY
CARGO_TARGET_DIR="$tmpdir/target" RUSTFLAGS="--cfg main_anchor --check-cfg=cfg(main_anchor)" cargo build --quiet --release --manifest-path "$tmpdir/Cargo.toml"
cp "$tmpdir/target/release/layout-anchor" "$out"
