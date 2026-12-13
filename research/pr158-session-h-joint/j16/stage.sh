#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS
mkdir -p out bin tcp/bin j1
cp ../frame/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,client-view.py,sections.py} .
cp ../frame/tcp/{client,panel2.py,run.py} tcp/
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
for a in anchor base joint;do
   ln -s "../frame/$a" "$a"
   cp ../frame/out/"$a".{tree,id} out/
   ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
   python3 -B identity.py "$a"|cmp - out/"$a".tree
   if [ "$a" != base ];then ln -s "../../frame/bin/sessions-$a-builtin" "bin/sessions-$a-builtin";fi
done
ln -s joint tcp/bin/alias
ln -s sessions-joint-builtin bin/sessions-alias-builtin
sed -n '/^build(){/,/^}/p' ../build.sh >function.sh
source function.sh
for a in view batch;do
    mkdir -p "$a"
    tar -C joint --exclude='target*' -cf - . |tar -C "$a" -xf -
    python3 -B shape.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a"/src/byte_memory/{access,read,table,table/compact}.rs
    python3 -B identity.py "$a" >out/"$a".tree
    diff -qr joint/src "$a/src" >out/"$a"-source.txt || test $? = 1
    diff -qr joint/crates "$a/crates"
    cmp joint/Cargo.lock "$a/Cargo.lock"
    cat out/"$a"-source.txt
done
(cat out/*.tree;sha256sum *.py *.sh tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
check(){
    local a=$1
    cd "$a"
    cargo fmt --all -- --check
    cargo test --locked -j5 -p nazo-state --lib --test byte_memory --test compact_refill --test compact_deadline --test ttl -- --test-threads=2
    cargo clippy --locked -j5 -p nazo-state --all-features --lib -- -D warnings
}
date -u
pids=()
for a in view batch;do
    (build "$a") >"out/release-$a.log" 2>&1 &pids+=("$!")
    (check "$a") >"out/test-$a.log" 2>&1 &pids+=("$!")
done
status=0
for p in "${pids[@]}";do wait "$p"||status=1;done
echo "$status" >built
date -u
test "$status" = 0
