#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_REGISTER H_FOCUS
test "$(cat profile.rc)" = 0
test ! -d meter
mkdir meter
tar -C anchor --exclude='target*' -cf - .|tar -C meter -xf -
python3 -B ../identity.py meter|sed 's/^meter /anchor /'|cmp - out/anchor.tree
python3 -B instrument.py
python3 -B ../identity.py meter >out/meter.tree
(cd meter; CARGO_TARGET_DIR="$PWD/target-count" cargo build --locked -j3 -p nazo-state-server --bin nazo-state-server) >out/meter.log 2>&1
s=meter/target-count/debug/nazo-state-server
sha256sum "$s" instrument.py fields.txt count.py >out/meter.id
readelf -n "$s"|grep 'Build ID' >>out/meter.id
python3 -B count.py >out/requests.jsonl
test "$(wc -l <out/requests.jsonl)" = 14
echo 0 >counted
