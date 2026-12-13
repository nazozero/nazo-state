#!/bin/bash
set -euo pipefail
test "$(cat ../line/timed)" = 0
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p bin tcp/bin out j1
cp ../line/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,client-view.py,sections.py,function.sh} .
cp ../line/tcp/{client,panel2.py,run.py} tcp/
sed "s/if name.endswith('::step_with_session/if name.replace('::step_bound','::step_with_session').endswith('::step_with_session/" ../line/code.py >code.py
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
for a in anchor base joint;do
    ln -s "../line/$a" "$a"
    cp ../line/out/"$a".{tree,id} out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    if [ "$a" != base ];then ln -s "../../line/bin/sessions-$a-builtin" "bin/sessions-$a-builtin";fi
    python3 -B identity.py "$a"|cmp - out/"$a".tree
done
ln -s joint tcp/bin/alias
ln -s sessions-joint-builtin bin/sessions-alias-builtin
source function.sh
for a in seam relay;do
    mkdir -p "$a"
    tar -C joint --exclude='target*' -cf - . |tar -C "$a" -xf -
    python3 -B shape.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a"/crates/nazo-state-server/src/{lib,reactor,diagnostics}.rs
    python3 -B identity.py "$a" >out/"$a".tree
    diff -qr joint/crates "$a/crates" >out/"$a"-source.txt || test $? = 1
    diff -qr joint/src "$a/src"
    cmp joint/Cargo.lock "$a/Cargo.lock"
    cat out/"$a"-source.txt
done
(cat out/*.tree;sha256sum *.py *.sh tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
date -u
pids=()
for a in seam relay;do
    (build "$a") >"out/release-$a.log" 2>&1 &pids+=("$!")
done
status=0
for p in "${pids[@]}";do wait "$p"||status=1;done
echo "$status" >built
date -u
test "$status" = 0
