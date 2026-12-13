#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
test "$(cat built)" = 0
test ! -e out/short.jsonl
for a in anchor solo;do
    python3 -B identity.py "$a" |cmp - "out/$a.tree"
    sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' "out/$a.id" "out/blocked-$a.id" "out/pace-$a.id")
done
sha256sum bin/{sessions,blocked,pace}-*-builtin tcp/bin/* libhru.so tcp/client tcp/*.py *.py *.rs *.md *.sh direct.diff >out/links.txt
python3 -B code.py anchor solo >out/code.jsonl
python3 -B observe_edge.py solo >out/edge.jsonl
python3 -B observe_wire.py solo >out/oracle.jsonl
python3 -B public.py solo >out/public.jsonl
python3 -B client-view.py solo >out/client-view.jsonl
python3 -B sections.py solo >out/sections.jsonl
python3 -B counter.py check solo >out/toggle.jsonl
python3 -B emb13.py counters anchor,solo 1 >out/calls.jsonl
python3 -B pace-panel.py count >out/intermittent-count.jsonl
python3 -B - <<'PY'
import json
from pathlib import Path
for name in ('calls','intermittent-count'):
    c=list(map(json.loads,Path('out/'+name+'.jsonl').read_text().splitlines()))
    assert len(c)==16
    assert all((v['events'][9]==v['work'] if v['arm']=='anchor' else 0<v['events'][9]<=v['work']) for v in c)
    assert all(v['events'][10]==0 for v in c)
    if name=='intermittent-count':
        assert all(v['events'][9]>=v['batches'] for v in c)
for a in ('anchor','solo'):
    data=list(map(json.loads,Path('out/blocked-'+a+'.jsonl').read_text().splitlines()))
    assert len(data)==3 and [v['off_cpu_events'] for v in data]==[1,0,1]
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
arms=anchor,self,solo
for t in service short large cadence; do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$arms" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$arms" 6 >"out/$t.jsonl";;
        cadence) python3 -B pace-panel.py time >out/cadence.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
echo 0 >timed
