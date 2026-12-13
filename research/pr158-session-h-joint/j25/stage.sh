#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR
case "${1:-init}" in
init)
test ! -e out
mkdir -p bin out tcp/bin j1
from=../pulse22
cp "$from"/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,observe_edge.py,client-view.py,sections.py,function.sh,code.py,blocked.rs,link-control.sh} .
cp "$from"/tcp/{client,panel2.py,run.py} tcp/
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
a=anchor
ln -s "$from/$a" "$a"
cp "$from"/out/anchor.{tree,id} out/
ln -s "../../anchor/target-builtin/release/nazo-state-server" tcp/bin/anchor
ln -s "../../pulse22/bin/sessions-anchor-builtin" bin/sessions-anchor-builtin
ln -s anchor tcp/bin/self
python3 -B identity.py anchor|cmp - out/anchor.tree
grep -q ' a4387d5361a698272c43b8545a69048b13a14a55 a173ab062fb6e169a6678993f2c1388a76a85377 a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/anchor.tree
sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' out/anchor.id)
python3 -B cadence.py
rustfmt --edition 2024 pace.rs
d=crates/nazo-state-server/src
mkdir solo
tar -C anchor --exclude='target*' -cf - . |tar -C solo -xf -
python3 -B shape.py "$2"
echo "$2" >out/choice.txt
rustfmt --edition 2024 --config skip_children=true "solo/$d/"{diagnostics.rs,diagnostics/cpu.rs,embedded.rs}
diff -qr "anchor/$d" "solo/$d" >out/solo.txt ||test $? = 1
cat out/solo.txt
test "$(wc -l <out/solo.txt)" = 3
for p in "$d/"{diagnostics.rs,diagnostics/cpu.rs,embedded.rs}; do
    diff -u --label a/"$p" --label b/"$p" "anchor/$p" "solo/$p" ||test $? = 1
done >direct.diff
python3 -B identity.py solo|tee out/solo.tree
(cat out/*.tree;sha256sum *.py *.rs *.sh *.md tcp/{client,run.py,panel2.py} direct.diff;rustc -Vv;date -u) >out/inputs.txt
;;
build)
source function.sh
check(){
    cd solo
    cargo fmt --all -- --check
    cargo test --locked -j3 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
    cargo test --locked -j3 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
    cargo test --locked -j3 -p nazo-state-server --lib --test diagnostics_families --no-default-features -- diagnostics:: client:: commands::metadata stats_only --test-threads=1
    cargo clippy --locked -j3 -p nazo-state-server --lib --tests --all-features -- -D warnings
}
date -u
(build solo) >out/release-solo.log 2>&1 & p=$!
(check) >out/guard-solo.log 2>&1 & q=$!
rc=0
control(){
    a=$1
    bash link-control.sh "$a" builtin commands >"out/blocked-$a.id"
    timeout 20 "bin/blocked-$a-builtin" "$a" |tee "out/blocked-$a.jsonl"
    bash link-pace.sh "$a" builtin commands >"out/pace-$a.id"
}
control anchor
wait "$q" ||rc=1
wait "$p" ||rc=1
test "$rc" = 0
control solo
echo 0 >built
date -u
;;
*) exit 2;;
esac
