#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
test "$(cat built)" = 0
if test -s ../visit/border.rc;then test "$(cat ../visit/border.rc)" = 0;fi
ln -s joint alias
for a in anchor joint split;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
sha256sum tcp/bin/* bin/sessions-*-builtin tcp/client tcp/*.py *.py *.sh sessions.rs >out/links.txt
python3 -B code.py joint split >out/code.jsonl
python3 -B observe_edge.py joint split >out/edge.jsonl
python3 -B observe_wire.py split >out/oracle.jsonl
python3 -B public.py split >out/public.jsonl
python3 -B client-view.py split >out/client-view.jsonl
python3 -B sections.py split >out/sections.jsonl
python3 -B counter.py check joint split >out/toggle.jsonl
python3 -B reader.py count >out/read-counter.jsonl
python3 -B emb13.py counters joint,split 1 >out/calls.jsonl
python3 -B ru13.py joint split >out/count.jsonl
python3 -B - <<'PY'
import json
c=list(map(json.loads,open('out/calls.jsonl')))
assert len(c)==16
assert all(v['events'][9]==v['work'] and v['events'][10]==0 for v in c)
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
arms=joint,alias,split,anchor
for t in service short large long read;do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$arms" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$arms" 6 >"out/$t.jsonl";;
        long) python3 -B reader.py timed >out/long.jsonl;;
        read) python3 -B counter.py read joint alias split anchor >out/read.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
echo 0 >timed
