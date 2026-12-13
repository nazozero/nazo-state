#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
test "$(cat built)" = 0
test ! -e out/short.jsonl
if [ ! -e anchor ]; then
    ln -s ../pulse22/anchor anchor
    ln -s ../../anchor/target-builtin/release/nazo-state-server tcp/bin/anchor
fi
for a in burst owner stamp; do
    python3 -B identity.py "$a" |cmp - "out/$a.tree"
    sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' "out/$a.id" "out/blocked-$a.id")
done
python3 -B meter23.py
sha256sum bin/{sessions,blocked}-*-builtin tcp/bin/* libhru.so tcp/client tcp/*.py *.py *.rs *.md *.sh >out/links.txt
python3 -B code.py burst owner stamp >out/code.jsonl
python3 -B elf.py burst owner stamp >out/embedded-asm.jsonl
python3 -B observe_edge.py owner stamp >out/edge.jsonl
python3 -B observe_wire.py owner stamp >out/oracle.jsonl
python3 -B public.py owner stamp >out/public.jsonl
python3 -B client-view.py owner stamp >out/client-view.jsonl
python3 -B sections.py owner stamp >out/sections.jsonl
python3 -B counter.py check owner stamp >out/toggle.jsonl
python3 -B emb13.py counters burst,owner,stamp 1 >out/calls.jsonl
python3 -B meter.py counters burstOff,ownerOff,stampOff 1 >out/off.jsonl
python3 -B - <<'PY'
import json
from pathlib import Path
for name in ('calls','off'):
    c=list(map(json.loads,Path('out/'+name+'.jsonl').read_text().splitlines()))
    assert len(c)==24
    assert all(0<v['events'][9]<=v['work'] for v in c) if name=='calls' else all(v['events'][9]==0 for v in c)
    if name=='calls': assert all(v['events'][10]==0 for v in c)
for a in ('burst','owner','stamp'):
    data=list(map(json.loads,Path('out/blocked-'+a+'.jsonl').read_text().splitlines()))
    assert len(data)==3 and [v['off_cpu_events'] for v in data]==[1,0,1]
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
arms=burst,alias,owner,stamp
for t in service short large budget; do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$arms" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$arms" 6 >"out/$t.jsonl";;
        budget) python3 -B meter.py cpu burst,alias,stamp,burstOff,stampOff 6 >out/budget.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
echo 0 >timed
