#!/usr/bin/env bash
# Run from a new empty Linux directory; supply the path to the checked-out evidence.
set -eu
e=$(realpath "$1")
repo=https://github.com/nazozero/nazo-state
git clone -q "$repo" source
git -C source worktree add -q --detach ../test/base 18a9161ee3bc104279f9ed3b6cdd809527bd4675
tar xf "$e/driver-src.tgz"
mkdir -p arms full
export CARGO_TARGET_DIR="$PWD/target"
cp test/driver/generic.rs frozen-driver.rs
python3 - <<'PY'
from pathlib import Path
p=Path('test/driver/generic.rs');s=p.read_text()
s=s.replace('DurableStore::open_parallel_with_shards','DurableStore::open_with_shards')
a=s.index('if a[1]=="nazo-reused"');b=s.index('let db=open',a)
p.write_text(s[:a]+s[b:])
PY
cargo +1.100.0 build --release --locked --manifest-path test/driver/Cargo.toml --bin generic
cp target/release/generic arms/base
git -C test/base checkout -q --detach b912edae583ab899081b78b3306b6261a7265d2d
cp frozen-driver.rs test/driver/generic.rs
cargo +1.100.0 build --release --locked --manifest-path test/driver/Cargo.toml --bins
for b in generic iface records multinative persist;do cp "target/release/$b" full/;done
cp full/generic arms/new
cargo +1.100.0 build --release --locked --manifest-path test/base/Cargo.toml --features persistence --example txn266 --example race266 --example pad266 --example maint266
for b in txn266 race266 pad266 maint266;do cp "target/release/examples/$b" full/;done
cargo +1.100.0 build --release --locked --manifest-path test/base/Cargo.toml -p nazo-state-server
cp target/release/nazo-state-server full/affinity
cc -shared -fPIC -pthread probe.c -o full/probe.so
cc -shared -fPIC -pthread race.c -o full/race.so
for b in fault ckcut map pad;do cc -shared -fPIC "$b.c" -o "full/$b.so";done
cc -shared -fPIC cut3.c -o full/cut.so
cargo +1.100.0 test --release --locked --workspace --all-features --manifest-path test/base/Cargo.toml
python3 "$e/controls.py" current
python3 "$e/extra.py"
python3 "$e/pad.py"
python3 "$e/maint.py" "${2:-gb1}"
python3 "$e/panel.py" "${2:-gb1}" compact
