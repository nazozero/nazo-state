#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_COMPENSATION_COST LD_PRELOAD
test "$(cat ../usage/conclusion)" = 0
mkdir out bin
cp ../usage/{driver.rs,link.sh,run.py,identity.py,cases.py,watch8.rs} .
sed -i '/^    cells=\[c for/d' cases.py
# All 26 native cases including >=4 callers; watch only the prototypes with new state.
for name in exact base gap;do
    ln -s "../usage/$name" "$name"
    cp "../usage/out/$name.tree" out/
    python3 -B identity.py "$name" |cmp - "out/$name.tree"
    ln -s "../../usage/bin/$name-direct" "bin/$name-direct"
    if [ "$name" != base ];then ln -s "../../usage/bin/w8-$name" "bin/w8-$name";fi
done
ln -s exact-direct bin/repeat-direct
ln -s w8-exact bin/w8-repeat
for a in sum last sumlast slot;do
    ref=exact
    if [ "$a" = slot ];then ref=gap;fi
    mkdir "$a"
    tar -C "$ref" --exclude='target*' -cf - .|tar -C "$a" -xf -
    python3 -B shape.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a"/src/byte_memory/{table,usage,table/compact}.rs
    python3 -B identity.py "$a" >out/"$a".tree
    diff -qr "$ref/src" "$a/src" >out/"$a"-source.txt || test $? = 1
    cmp "$a/Cargo.lock" exact/Cargo.lock
    cat out/"$a"-source.txt
done
(sha256sum *.py *.rs *.sh exact/Cargo.lock;date -u;rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/inputs.txt
sed -n '/^build(){/,/^}/p' ../usage/start.sh >build-fn.sh
cat out/*.tree
