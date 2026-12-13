#!/bin/bash
set -eu
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
sed -n '/^check(){/,/^}/p' ../gates.sh >check-one.sh
source check-one.sh
proof() {
    local a="$1" dst="witness-$1"
    mkdir "$dst"
    tar -C "$a" --exclude='target*' -cf - .|tar -C "$dst" -xf -
    local full;full=$(realpath "$dst")
    (cd sq6-a;python3 -B check-entry.py "$full")
    cat witness.rs >>"$dst"/crates/nazo-state-server/src/diagnostics.rs
    (cd "$dst";cargo test -j4 --locked -p nazo-state-server --lib -- count_observation_entries h_check_layout --nocapture --test-threads=1)
}
pids=()
for a in joint inner order;do (check "$a") >"out/gate-$a.log" 2>&1 &pids+=("$!");done
for a in anchor order inner;do (proof "$a") >"out/proof-$a.log" 2>&1 &pids+=("$!");done
status=0
for pid in "${pids[@]}";do wait "$pid" || status=1;done
test "$status" = 0
for a in anchor order inner;do
    grep -E -o '(OBS-H|H-LAYOUT).*' "out/proof-$a.log" >"out/entries-$a.txt"
    grep -q '2 passed; 0 failed' "out/proof-$a.log"
    grep -q 'H-LAYOUT' "out/entries-$a.txt"
done
python3 -B - <<'PY'
from pathlib import Path
import ast,re
def rows(name):
    data=Path('out/entries-'+name+'.txt').read_text()
    return {k:(ast.literal_eval(s),rest) for k,s,rest in re.findall(r'OBS-H (\w+ \w+) (\[.*?\]) (.+)',data)}
a,o,i=map(rows,('anchor','order','inner'))
assert a==o and a.keys()==i.keys() and len(a)==20,(len(a),len(i))
for key,(initial,reply) in a.items():
    now,end=i[key]
    assert reply==end and initial[1]==now[1] and initial[3:]==now[3:],(key,initial,now)
    if key.split()[-1] in ('get','set','mget'):
        assert initial[:4]==[2,1,2,1] and now[:4]==[1,1,1,1],(key,initial,now)
PY
date -u
