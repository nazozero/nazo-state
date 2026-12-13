#!/bin/bash
# Confirm the selected full-function bundle on iqu after J10. No timing during a build.
set -euo pipefail
while ! test -s ../timed;do sleep 15;done
test "$(cat ../timed)" = 0
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS H158_OBS LD_PRELOAD
date -u
if ! test -s ../out/code.jsonl;then (cd ..;python3 -B code.py anchor read base carry joined >out/code.jsonl);fi
for a in anchor base read joined;do
    cp "../out/$a.id" out/
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    if [ "$a" != base ];then ln -s "../../bin/sessions-$a-builtin" "bin/sessions-$a-builtin";fi
done
ln -s anchor tcp/bin/self
ln -s sessions-anchor-builtin bin/sessions-self-builtin
cp ../{memory_wire.py,session_panel.py,observe_wire.py,public.py,client-view.py,sections.py,counter.py,ru13.py,emb13.py,libhru.so} .
cp ../tcp/{run.py,panel2.py,client} tcp/
ln -s ../libhru.so j1/libhru.so
ln -s ../tcp j1/tcp
sed -e "s/\],3)/],len(['anchor','self','read']))/" -e "s/'anchor','self','read'/'anchor','self','read','joint'/g" ../reader.py >reader.py
grep -Fq "len(['anchor','self','read','joint'])" reader.py
sed -n '/^build(){/,/^}/p' ../build.sh >function.sh
source function.sh
(build joint) >out/release-joint.log 2>&1
echo 0 >built
date -u
(
    cd joint
    cargo fmt --all -- --check
    cargo test --locked -j5 -p nazo-state-server --test diagnostics_families --test embedded_commands --test client_tracking --test session_routes -- --test-threads=2
    cargo test --locked -j5 -p nazo-state-server --no-default-features --test diagnostics_families --test embedded_commands -- --test-threads=2
) >out/final-guard.log 2>&1
bash verify.sh
echo 0 >checked
bash timed.sh service short large long
echo 0 >timed
date -u
