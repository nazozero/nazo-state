#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR
for f in built cw gated stable.rc;do test "$(cat "$f")" = 0;done
for a in anchor coarse stable;do
    python3 -B identity.py "$a"|cmp - "out/$a.tree"
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
test ! -e out/service.jsonl
sha256sum tcp/bin/* bin/sessions-*-builtin tcp/client tcp/*.py *.sh *.rs *.py *.md >out/links.txt
python3 -B live.py anchor coarse stable >out/real.jsonl
python3 -B observe_edge.py coarse stable >out/edge.jsonl
python3 -B observe_wire.py coarse stable >out/oracle.jsonl
python3 -B public.py coarse stable >out/public.jsonl
python3 -B ru13-extra.py anchor coarse stable >out/count.jsonl
python3 -B emb13-extra.py counters anchor,coarse,stable 1 >out/calls.jsonl
python3 -B - <<'PY'
import json
n=0
for t in map(json.loads,open('out/count.jsonl')):
    c=t['events'][13]
    if t['arm']=='anchor' or t['op']=='miss':
        assert c==0,(t,c)
    elif t['op'] in ('get','set','mget'):
        assert c>=t['work'],t
    n+=1
assert n==21
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
for t in service short;do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp; python3 -B panel2.py anchor,self,coarse,stable 1 01234567) >out/service.jsonl;;
        short) python3 -B session_panel.py short anchor,self,coarse,stable 6 >out/short.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
echo 0 >timed
