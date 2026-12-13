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
ln -s "$from/burst" burst
cp "$from"/out/burst.{tree,id} out/
cp "$from"/out/blocked-burst.{jsonl,id} out/
ln -s "../../burst/target-builtin/release/nazo-state-server" tcp/bin/burst
ln -s "../../pulse22/bin/sessions-burst-builtin" bin/sessions-burst-builtin
ln -s "../../pulse22/bin/blocked-burst-builtin" bin/blocked-burst-builtin
ln -s burst tcp/bin/alias
ln -s sessions-burst-builtin bin/sessions-alias-builtin
python3 -B identity.py burst|cmp - out/burst.tree
grep -q ' a4387d5361a698272c43b8545a69048b13a14a55 aa80e2d1902b2e3cd2605826d0d0871b08a28dbe a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/burst.tree
sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' out/{burst,blocked-burst}.id)
d=crates/nazo-state-server/src
for a in owner stamp;do
    mkdir "$a"
    tar -C burst --exclude='target*' -cf - . |tar -C "$a" -xf -
    python3 -B shape.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a/$d/"{diagnostics.rs,diagnostics/cpu.rs,embedded.rs}
    diff -qr "burst/$d" "$a/$d" >"out/$a.txt" || test $? = 1
    cat "out/$a.txt"
    python3 -B identity.py "$a" > "out/$a.tree"
done
test "$(wc -l <out/owner.txt)" = 1
test "$(wc -l <out/stamp.txt)" = 3
(cat out/*.tree;sha256sum *.py *.rs *.sh *.md tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
;;
build)
source function.sh
check(){
    cd "$1"
    cargo fmt --all -- --check
    if [ "$1" = owner ];then
        cargo test --locked -j3 -p nazo-state-server --lib --test diagnostics_families -- cpu_sample_has_one_connection_thread_and_fixed_origin two_stores_reuse --test-threads=1
    else
        cargo test --locked -j3 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
        cargo test --locked -j3 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
        cargo test --locked -j3 -p nazo-state-server --lib --test diagnostics_families --no-default-features -- diagnostics:: client:: commands::metadata stats_only --test-threads=1
    fi
    cargo clippy --locked -j3 -p nazo-state-server --lib --tests --all-features -- -D warnings
}
for a in owner stamp;do
    echo "$a" "$(date -u)"
    (build "$a") >"out/release-$a.log" 2>&1 & p=$!
    rc=0
    (set -e;check "$a") >"out/guard-$a.log" 2>&1 & q=$!
    wait "$q" || rc=1
    wait "$p" || rc=1
    echo "$rc" >"$a.rc"
    test "$rc" = 0
    bash link-control.sh "$a" builtin commands >"out/blocked-$a.id"
    timeout 20 "bin/blocked-$a-builtin" "$a" >"out/blocked-$a.jsonl"
    cat "out/blocked-$a.jsonl"
done
echo 0 >built
date -u
;;
*) exit 2;;
esac
