#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD CARGO_TARGET_DIR H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat ../hold35/rc)" = 0
test ! -e delta
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
mkdir out delta
cp ../hold35/out/checked-reuse.tree out/
tar -C ../hold35/check-reuse --exclude='target*' --exclude='./extra.rs' -cf - .|tar -C delta -xf -
python3 -B ../identity.py delta|sed 's/^delta /check-reuse /' |cmp - out/checked-reuse.tree
python3 -B change.py delta
python3 -B finish.py
t=delta/src/byte_memory/table/memory_tests.rs
printf '\n' >>"$t";cat extra.rs >>"$t"
rustfmt --edition 2024 --config skip_children=true delta/src/byte_memory/{mod,table,usage}.rs "$t"
python3 -B ../identity.py delta|tee out/delta.tree
diff -qr ../hold35/check-reuse/src delta/src >out/changes.txt||test $? = 1
test "$(wc -l <out/changes.txt)" = 4
date -u;echo 0 >ready
(cd delta;CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server)>out/release.log 2>&1
python3 -B ../identity.py delta|cmp - out/delta.tree
s=delta/target-builtin/release/nazo-state-server
sha256sum "$s" >out/delta.id
readelf -n "$s"|grep 'Build ID' >>out/delta.id
date -u;echo 0 >built
