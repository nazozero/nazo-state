#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat ../joint33/rc)" = 0
test ! -e reuse
mkdir reuse
tar -C ../joint33/local --exclude='target*' -cf - .|tar -C reuse -xf -
python3 -B ../identity.py reuse|sed 's/^reuse /local /'|cmp - ../joint33/out/local.tree
python3 -B change.py reuse
rustfmt --edition 2024 --config skip_children=true reuse/src/byte_memory/{mod.rs,usage.rs,table.rs,table/compact.rs}
python3 -B ../identity.py reuse|tee out/reuse.tree
cmp reuse/Cargo.lock ../joint33/local/Cargo.lock
diff -qr ../joint33/local/src reuse/src >out/changes.txt || test $? = 1
test "$(wc -l <out/changes.txt)" = 4
echo 0 >ready
date -u
(cd reuse; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/reuse-release.log 2>&1
python3 -B ../identity.py reuse|cmp - out/reuse.tree
sha256sum reuse/target-builtin/release/nazo-state-server >out/reuse.id
readelf -n reuse/target-builtin/release/nazo-state-server|grep 'Build ID' >>out/reuse.id
date -u
