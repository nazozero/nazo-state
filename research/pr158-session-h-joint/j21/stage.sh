#!/bin/bash
# Only run after all concurrent measurements have completed on this host.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
if test -d ../visit;then
    while ! test -s ../visit/timed;do sleep 10;done
    test "$(cat ../visit/timed)" = 0
fi
test "$(cat ../line/timed)" = 0
test ! -e out
mkdir -p out bin tcp/bin j1
cp ../line/{identity.py,sessions.rs,sessions_link.sh,session_panel.py,emb13.py,public.py,memory_wire.py,libhru.so,counter.py,ru13.py,observe_wire.py,client-view.py,sections.py,function.sh,code.py} .
cp ../line/tcp/{client,panel2.py,run.py} tcp/
ln -s ../tcp j1/tcp
ln -s ../libhru.so j1/libhru.so
ln -s ../sq6-m sq6-m
for a in anchor joint;do
    ln -s "../line/$a" "$a"
    cp ../line/out/"$a".{tree,id} out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    ln -s "../../line/bin/sessions-$a-builtin" "bin/sessions-$a-builtin"
    python3 -B identity.py "$a" |cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
ln -s joint tcp/bin/alias
ln -s sessions-joint-builtin bin/sessions-alias-builtin
sed "s/src='anchor' if arm=='self'/src='joint' if arm=='alias'/;s/'anchor','self','read','joint'/'anchor','alias','split','joint'/g" ../line/reader.py >reader.py
grep -q "src='joint' if arm=='alias'" reader.py
grep -q "len(\['anchor','alias','split','joint'\])" reader.py
mkdir split
tar -C joint --exclude='target*' -cf - .|tar -C split -xf -
python3 -B shape.py
d=crates/nazo-state-server/src/diagnostics.rs
rustfmt --edition 2024 --config skip_children=true "split/$d"
diff -qr joint/src split/src
diff -qr joint/crates split/crates >out/split-source.txt || test $? = 1
cmp joint/Cargo.lock split/Cargo.lock
test "$(wc -l <out/split-source.txt)" = 1
grep -F "$d" out/split-source.txt
python3 -B identity.py split >out/split.tree
(cat out/*.tree;sha256sum *.py *.sh *.rs tcp/{client,run.py,panel2.py} "split/$d";rustc -Vv;date -u) >out/inputs.txt
source function.sh
check(){
    cd "$1"
    cargo fmt --all -- --check
    cargo test --locked -j3 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
    cargo test --locked -j3 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
    cargo test --locked -j3 -p nazo-state-server --lib --test diagnostics_families --no-default-features -- diagnostics:: client:: commands::metadata stats_only --test-threads=1
    cargo clippy --locked -j3 -p nazo-state-server --lib --tests --all-features -- -D warnings
}
date -u
(build split) >out/release-split.log 2>&1 & product=$!
(check split) >out/guard-split.log 2>&1 & suite=$!
status=0
wait "$product" || status=1
wait "$suite" || status=1
echo "$status" >built
exit "$status"
