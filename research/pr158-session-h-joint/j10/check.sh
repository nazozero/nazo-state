#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
test "$(cat built)" = 0
test "$(cat gated)" = 0
date -u
for a in base anchor read catalog local carry joined;do
    python3 -B identity.py "$a" | cmp - out/"$a".tree
    test -x tcp/bin/"$a"
    [[ "$a" = base ]] || test -x bin/sessions-"$a"-builtin
done
for name in carry local;do test "$(grep -c '^test result: ok. 2 passed' out/extra-"$name".log)" = 2;done
test "$(grep -c 'last-verb-check' out/extra-catalog.log)" = 2
ln -sfn anchor tcp/bin/self
ln -sfn sessions-anchor-builtin bin/sessions-self-builtin
sed -i "s/binary='composed'/binary='anchor'/" session_panel.py
grep -q "binary='anchor'" session_panel.py
sha256sum tcp/bin/* bin/sessions-* tcp/client tcp/{run,panel2}.py sessions.rs session_panel.py >out/links.txt
sed 's|thread/tools/redis_compat|anchor/tools/redis_compat|' sq6-q/public.py >public.py
sed "s/src='hbase'/src='anchor'/" sq6-p/counter_wire.py >counter.py
sed -e "s/'leaf'/'anchor'/g;s/'pull'/'read'/g;s/{32}/{168}/;s/{40}/{176}/" sq6-p/reader.py >reader.py
cp sq6-p/sections.py sq6-m/client-view.py .
taskset -c 168-191 python3 -B observe_wire.py anchor read catalog carry local joined >out/oracle.jsonl
taskset -c 168-191 python3 -B public.py anchor read catalog carry local joined >out/public.jsonl
taskset -c 168-191 python3 -B client-view.py anchor catalog read joined >out/client-view.jsonl
taskset -c 168-191 python3 -B sections.py anchor read catalog carry local joined >out/sections.jsonl
taskset -c 168-191 python3 -B counter.py check anchor read catalog carry local joined >out/toggle.jsonl
mkdir -p j1
ln -sfn ../tcp j1/tcp
(cat sq6-q/events.rs;echo;cat sq6-q/ru_extra.rs;echo;cat sq6-q/clock.rs)>hru.rs
rustc --edition 2024 -O --crate-type cdylib hru.rs --extern libc="$(find anchor/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
ln -sfn ../libhru.so j1/libhru.so
sed -e 's/10Q/13Q/g;s/,80,0/,104,0/g' sq6-q/ru_tcp.py >ru13.py
sed -e 's/10Q/13Q/g;s/,80,0/,104,0/g' session_panel.py >emb13.py
sed -i "s|../sq6-q/libhru.so|libhru.so|g" reader.py
sha256sum libhru.so hru.rs ru13.py emb13.py reader.py >out/count.id
python3 -B reader.py count >out/read-counter.jsonl
python3 -B emb13.py counters anchor,carry,local,joined,catalog,read 1 >out/calls.jsonl
python3 - <<'PY'
import json
d=list(map(json.loads,open("out/calls.jsonl")))
assert len(d)==48
for row in d:
    assert row["events"][9]==row["work"] and row["events"][10]==0,(row['arm'],row['events'])
PY
wc -l out/{oracle,public,client-view,sections,toggle,read-counter,calls}.jsonl
date -u
