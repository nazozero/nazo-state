#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
test "$(cat ../frame/timed)" = 0
mkdir -p bin tcp/bin out j1
cp ../frame/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,client-view.py,sections.py,function.sh} .
cp ../frame/tcp/{client,panel2.py,run.py} tcp/
sed -i 's/{168,170,172,174}/{138,137,148,143}/g;s/set(range(176,192))/{146,182,174,141}/g' tcp/run.py
grep -q '138,137,148,143' tcp/run.py
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
for a in anchor base;do
    ln -s "../frame/$a" "$a"
    cp ../frame/out/"$a".{tree,id} out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    if [ "$a" != base ];then ln -s "../../frame/bin/sessions-$a-builtin" "bin/sessions-$a-builtin";fi
    python3 -B identity.py "$a"|cmp - out/"$a".tree
done
ln -s anchor tcp/bin/self
ln -s sessions-anchor-builtin bin/sessions-self-builtin
sed -n '/^check(){/,/^}/p' ../gates.sh >checks.sh
source checks.sh
source function.sh
for a in span hint both;do
    mkdir "$a"
    tar -C anchor --exclude='target*' -cf - . |tar -C "$a" -xf -
    python3 -B shape.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a/crates/nazo-state-server/src/diagnostics.rs"
    python3 -B identity.py "$a" >out/"$a".tree
    diff -qr anchor/crates "$a/crates" >out/"$a"-source.txt || test $? = 1
    test "$(wc -l <out/"$a"-source.txt)" = 1
    diff -qr anchor/src "$a/src"
    cmp anchor/Cargo.lock "$a/Cargo.lock"
    cat out/"$a"-source.txt
done
(cat out/*.tree;sha256sum *.py *.sh tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
pids=()
for a in span hint both;do
    (build "$a") >"out/release-$a.log" 2>&1 &pids+=("$!")
    (check "$a") >"out/guard-$a.log" 2>&1 &pids+=("$!")
done
status=0
for p in "${pids[@]}";do wait "$p"||status=1;done
echo "$status" >built
date -u
test "$status" = 0
