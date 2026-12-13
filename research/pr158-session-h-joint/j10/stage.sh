#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
mkdir -p out bin tcp/bin
test "$(git -C code rev-parse base)" = 6b95449d493b72690265a5ec23ec0c7dcad1bf8e
test "$(git -C code rev-parse anchor)" = e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b
test "$(git -C code rev-parse read)" = 81ffdc2fd492cc5b351e2734ef755acc2ea099bc
cp sq6-r1/{sessions.rs,sessions_link.sh,session_panel.py,observe_wire.py,slowbench.py,report.py,slowreport.py,contrast.py,panel.py,memory_wire.py} .
cp sq6-r1/{run.py,panel2.py} tcp/
cp sq6-a/identity.py .
python3 -B sq6-q/scheduling.py tcp/run.py
sed -i 's/steal=sum(sched())-sum(st) if len(st)==4 else None/steal=None/' tcp/run.py
grep -q 'steal=None' tcp/run.py
for a in anchor base read;do
    python3 -B identity.py "$a" >out/"$a".tree
    diff -u <(echo "$a $(git -C code rev-parse "$a":src "$a":crates "$a":Cargo.lock |paste -sd ' ')") "out/$a.tree"
done
for a in carry local joined catalog;do
    root=anchor
    if [ "$a" = joined ];then root=read;fi
    mkdir "$a"
    tar -C "$root" --exclude='target*' -cf - .|tar -C "$a" -xf -
    if [ "$a" = catalog ];then python3 -B sq6-m/identity_verb.py catalog;else python3 -B sq6-n/bind.py "$a";fi
    (cd "$a";rustfmt --edition 2024 --config skip_children=true crates/nazo-state-server/src/{client,diagnostics,embedded}.rs)
    python3 -B identity.py "$a" >out/"$a".tree
done
cat sq6-n/bound_test.rs >turn.rs
sed -n '/^fn two_stores_reuse_connections_across_calling_threads/,$p' sq6-q/binding_tests.rs |sed '1i#[test]' >>turn.rs
rustfmt --edition 2024 --config skip_children=true turn.rs
test 2 = "$(grep -c '^#\[test\]' turn.rs)"
cat out/*.tree
