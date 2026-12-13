#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
test "$(cat ../built)" = 0
test "$(cat ../checked)" = 0
test "$(cat ../timed)" = 0
mkdir -p positions tcp/bin bin out
for f in anchor read joined base sq6-a sq6-p sq6-q;do ln -s "../$f" "$f";done
for f in sessions.rs sessions_link.sh memory_wire.py public.py observe_wire.py client-view.py sections.py counter.py identity.py turn.rs session_panel.py report.py panel.py ru13.py emb13.py libhru.so;do cp "../$f" .;done
ln -s ../sq6-m sq6-m
mkdir j1
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
cp ../tcp/{run.py,panel2.py,client} tcp/
for a in anchor joined read base;do
    cp "../out/$a.tree" "../out/$a.id" out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    if [[ "$a" != base ]];then ln -s "../../bin/sessions-$a-builtin" "bin/sessions-$a-builtin";fi
done
ln -s anchor tcp/bin/self
ln -s sessions-anchor-builtin bin/sessions-self-builtin
for a in order row joint probe inner;do
    case "$a" in
        order) ref=anchor;;
        row|probe) ref=read;;
        joint|inner) ref=joined;;
    esac
    mkdir "$a"
    tar -C "$ref" --exclude='target*' -cf - . | tar -C "$a" -xf -
    python3 -B make.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a"/crates/nazo-state-server/src/{engine,diagnostics}.rs
    python3 -B identity.py "$a" >"out/$a.tree"
    diff -qr "$ref/crates" "$a/crates" >"out/$a-diff.txt" || test $? = 1
    cmp "$ref/Cargo.lock" "$a/Cargo.lock"
done
date -u
python3 -B positions.py
rustfmt --edition 2024 positions.rs
sed -n '/^build(){/,/^}/p' ../build.sh >function.sh
source function.sh
pids=()
for a in order row joint probe inner;do
    (build "$a") >"out/release-$a.log" 2>&1 &pids+=("$!")
done
bash positions/link.sh anchor builtin commands >out/pos-anchor.id 2>&1 &pids+=("$!")
bash correctness.sh >gates.log 2>&1 &pids+=("$!")
status=0
for pid in "${pids[@]}";do wait "$pid" || status=1;done
test "$status" = 0
bash positions/link.sh order builtin commands >out/pos-order.id 2>&1
date -u
