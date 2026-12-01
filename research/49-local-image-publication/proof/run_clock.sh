#!/bin/sh
# Usage: run_clock.sh production_or_candidate_checkout work_dir label
# Use a fresh work_dir, with Cargo/Rust 1.100.0 on PATH and dependencies available.
set -eu
repo=$(cd "$1" && pwd)
work=$(mkdir -p "$2" && cd "$2" && pwd)
label=$3
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
rustc --version | grep '^rustc 1\.100\.0 '
mkdir -p "$work/$label/src" "$work/$label/examples"
cp "$repo/Cargo.lock" "$repo/Cargo.toml" "$work/$label/"
cp "$repo"/src/*.rs "$work/$label/src/"
cp "$here/clock.rs" "$work/$label/examples/clock.rs"
if test "$label" = mutant; then
    python3 - "$work/$label/src/durable.rs" <<'PY'
import sys
from pathlib import Path
p = Path(sys.argv[1])
s = p.read_text()
before = 'for shard in &self.inner.shards {\n            let table = shard.0.read();'
assert s.count(before) == 1
p.write_text(s.replace(before, before+'\n            let monotonic = Instant::now();'))
PY
fi
cc -O2 -Wall -Werror -fPIC -shared "$here/clock.c" -o "$work/libclockprobe.so"
# Only this fixture links the probe, never the published engine artifacts.
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
    CARGO_TARGET_DIR="$work/target" cargo rustc --manifest-path "$work/$label/Cargo.toml" \
    --offline --locked --features persistence --example clock -- \
    -L "native=$work" -l dylib=clockprobe
mkdir -p "$work/dbs"
db=$(mktemp -d "$work/dbs/$label.XXXXXX")
trap 'rm -rf "$db"' EXIT INT TERM
LD_LIBRARY_PATH="$work" LD_PRELOAD="$work/libclockprobe.so" \
    timeout 45s "$work/target/debug/examples/clock" "$db" "$label"
