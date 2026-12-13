#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
case "$1" in
    pu5) path=../frame ;;
    iqu) path=../line ;;
    *) exit 2 ;;
esac
test ! -e out
mkdir -p bin tcp/bin out j1
cp "$path"/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,client-view.py,sections.py,function.sh,code.py} .
cp "$path"/tcp/{client,panel2.py,run.py} tcp/
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
for a in anchor joint;do
    ln -s "$path/$a" "$a"
    cp "$path"/out/"$a".{tree,id} out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    ln -s "../$path/bin/sessions-$a-builtin" "bin/sessions-$a-builtin"
    python3 -B identity.py "$a" |cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
ln -s joint tcp/bin/alias
ln -s sessions-joint-builtin bin/sessions-alias-builtin
mkdir burst
tar -C joint --exclude='target*' -cf - .|tar -C burst -xf -
d=crates/nazo-state-server
if [ "$1" = pu5 ];then
    python3 -B - <<'PY'
from pathlib import Path
p=Path('burst/crates/nazo-state-server/tests/diagnostics_families.rs')
t=Path('../turn.rs').read_text()
control=t[t.index('#[test]\nfn two_stores_reuse_connections_across_calling_threads'):].replace('nazo_state::ByteStore::new','ByteStore::new')
p.write_text(p.read_text().rstrip()+'\n\n'+control)
PY
    rustfmt --edition 2024 --config skip_children=true "burst/$d/tests/diagnostics_families.rs"
fi
python3 -B identity.py burst >out/pre.tree
grep -q ' a4387d5361a698272c43b8545a69048b13a14a55 b8fcd4d26f463b1cce90e3d3beb59b55e521d80c a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/pre.tree
python3 -B shape.py
rustfmt --edition 2024 --config skip_children=true "burst/$d/src/"{diagnostics.rs,diagnostics/cpu.rs,embedded.rs}
diff -qr joint/$d/src burst/$d/src >out/diff.txt || test $? = 1
test "$(wc -l <out/diff.txt)" = 3
cat out/diff.txt
python3 -B identity.py burst >out/burst.tree
(cat out/*.tree; sha256sum *.py *.sh *.rs tcp/{client,run.py,panel2.py};rustc -Vv;date -u) >out/inputs.txt
source function.sh
check(){
    cd burst
    cargo fmt --all -- --check
    cargo test --locked -j3 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
    cargo test --locked -j3 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
    cargo test --locked -j3 -p nazo-state-server --lib --test diagnostics_families --no-default-features -- diagnostics:: client:: commands::metadata stats_only --test-threads=1
    cargo clippy --locked -j3 -p nazo-state-server --lib --tests --all-features -- -D warnings
}
date -u
(build burst) >out/release-burst.log 2>&1 & product=$!
status=0
if [ "$1" = iqu ];then
    (check) >out/guard-burst.log 2>&1 & suite=$!
    wait "$suite" ||status=1
fi
wait "$product" ||status=1
echo "$status" >built
date -u
exit "$status"
