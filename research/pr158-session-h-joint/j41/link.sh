#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
for st in checked-focus built-focus build.rc guard.rc;do test "$(cat "$st")" = 0;done
(cd ../load39;sha256sum --quiet -c out/links39.txt)
mkdir -p bin tcp/bin
cp ../load39/{sessions.rs,sessions_link.sh,session_panel.py,memory_wire.py,observe_edge.py,observe_wire.py,client-view.py} .
cp ../load39/tcp/{turn.py,client,rotate} tcp/
cp cases.py tcp/
ln -s ../../anchor/target-builtin/release/nazo-state-server tcp/bin/anchor
ln -s anchor tcp/bin/self
ln -s ../../focus/target-builtin/release/nazo-state-server tcp/bin/focus
ln -s ../../load39/bin/sessions-anchor-builtin bin/sessions-anchor-builtin
python3 -B checkcode.py >out/elves.jsonl
test "$(wc -l <out/elves.jsonl)" = 4
python3 -B observe_edge.py focus >out/edge.jsonl
python3 -B observe_wire.py anchor focus >out/wire.jsonl
python3 -B client-view.py anchor focus >out/client-view.jsonl
bash sessions_link.sh focus builtin commands >out/embedded-focus.id
cp ../load39/out/embedded-anchor.id out/
sha256sum *.sh *.py *.md *.rs tcp/*.py tcp/bin/* tcp/client tcp/rotate bin/* >out/links41.txt
echo 0 >linked
