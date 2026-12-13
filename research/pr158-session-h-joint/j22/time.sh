#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
test "$(cat built)" = 0
test "$(cat first.rc)" = 0
for a in anchor joint burst;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
if [ ! -e out/blocked-burst.jsonl ];then
    mv out/shadow.jsonl out/concurrent-shadow.jsonl
    bash controls.sh burst
fi
sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' out/blocked-{joint,burst}.id)
libs=joint/target-builtin/release/build
rustc --edition=2024 -O steps.rs --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o bin/tick
bin/tick >out/tick.jsonl
sha256sum bin/tick tcp/bin/* bin/sessions-*-builtin tcp/client tcp/*.py *.py *.sh *.rs >out/links.txt
python3 -B code.py anchor joint burst >out/code.jsonl
python3 -B observe_edge.py joint burst >out/edge.jsonl
python3 -B observe_wire.py burst >out/oracle.jsonl
python3 -B public.py burst >out/public.jsonl
python3 -B client-view.py burst >out/client-view.jsonl
python3 -B sections.py burst >out/sections.jsonl
python3 -B counter.py check joint burst >out/toggle.jsonl
python3 -B emb13.py counters joint,burst 1 >out/calls.jsonl
python3 -B ru13.py joint burst >out/count.jsonl
python3 -B - <<'PY'
import json
from pathlib import Path
c=list(map(json.loads,open('out/calls.jsonl')))
assert len(c)==16
assert all(v['events'][10]==0 and v['events'][9]>0 for v in c)
assert all(v['events'][9]==v['work'] for v in c if v['arm']=='joint')
for a in ('joint','burst'):
    data=list(map(json.loads,Path('out/blocked-'+a+'.jsonl').read_text().splitlines()))
    assert len(data)==3 and [v['off_cpu_events'] for v in data]==[1,0,1]
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
arms=joint,alias,burst,anchor
case "$1" in
    pu5) panels='short large' ;;
    iqu) panels='service short large' ;;
    *) exit 2;;
esac
for t in $panels;do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$arms" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$arms" 6 >"out/$t.jsonl";;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
echo 0 >timed
