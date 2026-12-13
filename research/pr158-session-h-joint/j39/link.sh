#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
for st in checked-first profiled counted first.rc built-first guard.rc;do test "$(cat "$st")" = 0;done
for arm in anchor first;do
  python3 -B ../identity.py "$arm"|cmp - "out/$arm.tree"
  head -1 "out/$arm.id"|sha256sum --quiet -c -
done
sha256sum --quiet -c out/profile.txt
cp ../solo25/{sessions.rs,sessions_link.sh,session_panel.py,memory_wire.py,observe_edge.py,observe_wire.py,client-view.py} .
mkdir -p bin
python3 -B observe_edge.py first >out/edge.jsonl
python3 -B observe_wire.py anchor first >out/wire.jsonl
python3 -B client-view.py anchor first >out/client-view.jsonl
python3 -B rotate.py
cp cases.py tcp/
rustc --edition=2024 -C opt-level=3 tcp/rotate.rs -o tcp/rotate
for a in anchor first;do
  bash sessions_link.sh "$a" builtin commands >"out/embedded-$a.id"
done
sha256sum *.sh *.py *.md *.rs tcp/*.py tcp/bin/* tcp/client tcp/rotate tcp/rotate.rs bin/* >out/links39.txt
echo 0 >linked
