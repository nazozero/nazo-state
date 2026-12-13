#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD CARGO_TARGET_DIR H158_OBS H_REGISTER
test "$(cat build.rc)" = 0
test -x positions/sessions-anchor-builtin
test -x positions/sessions-order-builtin
for a in anchor read joined order row joint probe inner base;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    test -x tcp/bin/"$a"
    [[ "$a" = base ]] || test -x bin/sessions-"$a"-builtin
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
sha256sum tcp/bin/* bin/sessions-*-builtin tcp/client tcp/*.py positions/sessions-*-builtin positions/panel.py sessions.rs positions.rs session_panel.py >out/links.txt
python3 -B observe_wire.py order row joint probe inner >out/oracle.jsonl
python3 -B public.py order row joint probe inner >out/public.jsonl
python3 -B client-view.py order row joint probe inner >out/client-view.jsonl
python3 -B sections.py order row joint probe inner >out/sections.jsonl
python3 -B counter.py check order row joint probe inner >out/toggle.jsonl
python3 -B emb13.py counters order,row,joint,probe,inner 1 >out/calls.jsonl
python3 -B ru13.py order row joint probe inner >out/count.jsonl
# Exercise both position orders before timing. Verify the caller-side data oracle.
for arm in anchor order;do
    for reg in near spread;do
        for n in 4 8;do
            printf 'go\nverify\n'|H_REGISTER="$reg" timeout 30s ./positions/sessions-"$arm"-builtin request mixed20 default "$n" 64 1024 >>out/check-positions.txt
        done
    done
done
grep -c '^ready' out/check-positions.txt|grep -qx 8
python3 - <<'PY'
import json
from pathlib import Path
d=list(map(json.loads,open('out/calls.jsonl')))
assert len(d)==40
for v in d:
    assert v['events'][9]==v['work'] and v['events'][10]==0
PY
date -u
wc -l out/*.jsonl
