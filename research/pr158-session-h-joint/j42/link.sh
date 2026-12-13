#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
for st in checked-direct built-direct build.rc guard.rc;do test "$(cat "$st")" = 0;done
(cd ../load39;sha256sum --quiet -c out/links39.txt)
(cd ../string37;sha256sum --quiet -c out/links37.txt)
mkdir -p bin tcp/bin
cp ../load39/{sessions.rs,sessions_link.sh,session_panel.py,memory_wire.py,observe_edge.py,observe_wire.py,client-view.py} .
cp ../load39/tcp/{turn.py,client,rotate} tcp/
cp ../string37/tcp/typed tcp/
cp ../string37/tcp/run.py tcp/typed_driver.py
cp cases.py tcp/
ln -s ../../anchor/target-builtin/release/nazo-state-server tcp/bin/anchor
ln -s anchor tcp/bin/self
ln -s ../../direct/target-builtin/release/nazo-state-server tcp/bin/direct
ln -s ../../load39/bin/sessions-anchor-builtin bin/sessions-anchor-builtin
ln -s ../solo25/j1 j1
python3 -B observe_edge.py direct >out/edge.jsonl
python3 -B observe_wire.py anchor direct >out/wire.jsonl
python3 -B client-view.py anchor direct >out/client-view.jsonl
for a in anchor direct;do
   libs="$a"/target-builtin/release/build
   dep=()
   while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
   rustc --edition=2024 -C opt-level=0 contract.rs "${dep[@]}" --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" --extern nazo_state_server="$(find "$libs/nazo-state-server" -name 'libnazo_state_server-*.rlib')" -o "bin/contract-$a"
done
python3 -B cross.py >out/cross.jsonl
test "$(wc -l <out/cross.jsonl)" = 6
bash sessions_link.sh direct builtin commands >out/embedded-direct.id
cp ../load39/out/embedded-anchor.id out/
sha256sum *.sh *.py *.md *.rs tcp/*.py tcp/bin/* tcp/client tcp/rotate tcp/typed bin/* j1/libhru.so >out/links42.txt
echo 0 >linked
