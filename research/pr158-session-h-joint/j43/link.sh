#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
for st in built checked-bound built-bound build.rc anchor.rc guard.rc;do test "$(cat "$st")" = 0;done
for arm in anchor bound;do
  python3 -B ../identity.py "$arm"|cmp - "out/$arm.tree"
  head -1 "out/$arm.id"|sha256sum --quiet -c -
done
(cd ../joint33;sha256sum --quiet -c out/links.txt)
mkdir -p bin tcp/bin
cp ../solo25/{sessions.rs,sessions_link.sh,session_panel.py,memory_wire.py,observe_edge.py,observe_wire.py,client-view.py} .
cp ../joint33/tcp/{client,run.py} tcp/
cp cases.py tcp/
for a in anchor bound;do ln -s "../../$a/target-builtin/release/nazo-state-server" tcp/bin/"$a";done
ln -s anchor tcp/bin/self
bash traits.sh anchor bound >out/traits.txt
python3 -B observe_edge.py bound >out/edge.jsonl
python3 -B observe_wire.py anchor bound >out/wire.jsonl
python3 -B client-view.py anchor bound >out/client-view.jsonl
python3 -B rotate.py
rustc --edition=2024 -C opt-level=3 tcp/rotate.rs -o tcp/rotate
python3 -B churn.py
for a in anchor bound;do
    bash sessions_link.sh "$a" builtin commands >"out/embedded-$a.id" &
    pid=$!
    bash life_link.sh "$a" builtin commands >"out/churn-$a.id"
    wait "$pid"
done
sha256sum *.sh *.py *.md *.rs tcp/*.py tcp/bin/* tcp/client tcp/rotate tcp/rotate.rs bin/* >out/links43.txt
echo 0 >linked
