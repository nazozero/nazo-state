#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
while ! test -s build.rc; do sleep 10;done
test "$(cat build.rc)" = 0
test "$(cat built)" = 0
for a in anchor base span hint both;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
python3 -B rotate.py
rustc --edition 2024 -O tcp/rotate.rs -o tcp/rotate
sha256sum tcp/bin/* bin/sessions-*-builtin tcp/client tcp/rotate tcp/rotate.rs tcp/*.py *.py *.sh sessions.rs >out/links.txt
python3 -B code.py anchor span hint both >out/code.jsonl
python3 -B observe_edge.py span hint both >out/edge.jsonl
python3 -B observe_wire.py span hint both >out/oracle.jsonl
python3 -B public.py span hint both >out/public.jsonl
python3 -B client-view.py span hint both >out/client-view.jsonl
python3 -B sections.py span hint both >out/sections.jsonl
python3 -B counter.py check span hint both >out/toggle.jsonl
python3 -B emb13.py counters anchor,span,hint,both 1 >out/calls.jsonl
python3 -B ru13.py anchor span hint both >out/count.jsonl
python3 -B - <<'PY'
import json
c=list(map(json.loads,open('out/calls.jsonl')))
assert len(c)==32
assert all(v['events'][9]==v['work'] and v['events'][10]==0 for v in c)
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
tcp=anchor,self,base,span,hint,both
emb=anchor,self,span,hint,both
for t in service short large;do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$tcp" 1 012345678) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$emb" 6 >"out/$t.jsonl";;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
