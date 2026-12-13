#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_PROFILE_FD H158_OBS H_REGISTER CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
while ! test -s ret;do sleep 5;done
for f in built ret;do test "$(cat "$f")" = 0;done
for a in joint anchor base seam relay;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id)
done
export CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
for a in seam relay;do
    (
       cd "$a"
       cargo fmt --all -- --check
       cargo test --locked -j4 -p nazo-state-server --test diagnostics_families --test embedded_commands --test client_tracking --test session_routes -- --test-threads=2
       if [ "$a" = relay ];then
           cargo clippy --locked -j4 -p nazo-state-server --lib --all-features -- -D warnings
           cargo test --locked -j4 -p nazo-state-server --no-default-features --test diagnostics_families --test embedded_commands -- --test-threads=2
           cargo test --locked -j4 -p nazo-state-server --lib -- turn_admission_tests script::work --test-threads=2
       fi
    ) >"out/guard-$a.log" 2>&1
done
python3 -B code.py anchor joint seam relay >out/code.jsonl
sha256sum tcp/bin/* bin/sessions-*-builtin tcp/client tcp/*.py sessions.rs session_panel.py >out/links.txt
python3 -B observe_wire.py seam relay >out/oracle.jsonl
python3 -B public.py seam relay >out/public.jsonl
python3 -B client-view.py seam relay >out/client-view.jsonl
python3 -B sections.py seam relay >out/sections.jsonl
python3 -B counter.py check seam relay >out/toggle.jsonl
python3 -B emb13.py counters seam,relay 1 >out/calls.jsonl
python3 -B ru13.py joint seam relay >out/count.jsonl
python3 -B - <<'PY'
import json
c=list(map(json.loads,open('out/calls.jsonl')))
assert len(c)==16
assert all(v['events'][9]==v['work'] and v['events'][10]==0 for v in c)
PY
sha256sum --quiet -c out/links.txt
echo 0 >checked
tcp=joint,alias,seam,relay,anchor,base
emb=joint,alias,seam,relay
for t in service short large;do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp;python3 -B panel2.py "$tcp" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$emb" 6 >"out/$t.jsonl";;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
