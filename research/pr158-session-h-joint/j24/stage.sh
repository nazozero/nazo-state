#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR
mkdir -p out bin tcp/bin j1
from=../pulse22
cp "$from"/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,observe_edge.py,client-view.py,sections.py,function.sh,code.py} .
cp "$from"/tcp/{client,panel2.py,run.py} tcp/
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
ln -s "$from/anchor" anchor
cp "$from"/out/anchor.{tree,id} out/
ln -s ../../anchor/target-builtin/release/nazo-state-server tcp/bin/anchor
ln -s ../../pulse22/bin/sessions-anchor-builtin bin/sessions-anchor-builtin
ln -s anchor tcp/bin/self
ln -s sessions-anchor-builtin bin/sessions-self-builtin
python3 -B identity.py anchor|cmp - out/anchor.tree
grep -q ' a4387d5361a698272c43b8545a69048b13a14a55 a173ab062fb6e169a6678993f2c1388a76a85377 a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/anchor.tree
sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/anchor.id)
mkdir coarse
tar -C anchor --exclude='target*' -cf - . | tar -C coarse -xf -
python3 -B shape.py
rustfmt --edition 2024 --config skip_children=true coarse/{src/byte_memory/access.rs,crates/nazo-linux-io/src/lib.rs}
for d in src crates; do
    diff -qr "anchor/$d" "coarse/$d" >"out/$d.txt" || test $? = 1
    cat "out/$d.txt"
    test "$(wc -l <"out/$d.txt")" = 1
done
python3 -B identity.py coarse >out/coarse.tree
(cat out/*.tree;sha256sum *.py *.sh *.rs *.md tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
source function.sh
check(){
    cd coarse
    cargo fmt --all -- --check
    cargo test --locked -j5 -p nazo-state --lib --test byte_memory --test compact_refill --test compact_deadline --test ttl -- --test-threads=2
    cargo test --locked -j5 -p nazo-linux-io
    cargo clippy --locked -j5 -p nazo-state -p nazo-linux-io --all-features --lib -- -D warnings
}
date -u
(build coarse) >out/release-coarse.log 2>&1 & p=$!
(check) >out/test-coarse.log 2>&1 & q=$!
rc=0
wait "$q" || rc=1
wait "$p" || rc=1
echo "$rc" >built
date -u
exit "$rc"
