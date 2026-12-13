#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0
unset LD_PRELOAD H_PROFILE_FD H158_OBS CARGO_TARGET_DIR
for a in anchor base read joined joint;do
    python3 -B identity.py "$a" |cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
sha256sum --quiet -c out/source.txt
sha256sum tcp/bin/* bin/sessions-* tcp/client tcp/{run,panel2}.py sessions.rs session_panel.py reader.py >out/links.txt
python3 -B code.py anchor base read joined joint >out/code.jsonl
python3 -B observe_wire.py joint >out/oracle.jsonl
python3 -B public.py joint >out/public.jsonl
python3 -B client-view.py joint >out/client-view.jsonl
python3 -B sections.py joint >out/sections.jsonl
python3 -B counter.py check joint >out/toggle.jsonl
python3 -B reader.py count >out/read-counter.jsonl
python3 -B emb13.py counters anchor,joint 1 >out/calls.jsonl
python3 -B ru13.py anchor joint >out/count.jsonl
python3 -B - <<'PY'
import json
raw=list(map(json.loads,open('out/calls.jsonl')))
assert len(raw)==16 and all(x['events'][9]==x['work'] and x['events'][10]==0 for x in raw)
PY
wc -l out/*.jsonl
date -u
