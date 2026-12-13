#!/bin/bash
# Source matched A combo. No benchmarks if actual protocol, accounting, or prior gates fail.
set -euo pipefail
unset H158_OBS H_COMPENSATION_COST LD_PRELOAD
for rc in first-built borrow-built bound-built checked;do test "$(cat "$rc")" = 0;done
date -u
for a in actual exact threaded borrow bound;do
    python3 -B identity.py "$a" |cmp - "out/$a.tree"
    test -x tcp/bin/"$a"
    test -x bin/sessions-"$a"-builtin
done
sha256sum tcp/bin/* bin/* tcp/client tcp/{run,panel2}.py sessions.rs >out/links.txt
taskset -c 32-55 python3 -B observe_wire.py actual exact threaded borrow bound >out/oracle.jsonl
ln -s ../sq6-q/libdeny.so libdeny.so
sed "s/if arm=='thread':/if arm in ('threaded','bound'):/" public.py >public-a.py
taskset -c 32-55 python3 -B public-a.py actual exact threaded borrow bound >out/public.jsonl
sed "s/src='hbase'/src='exact'/" ../sq6-p/counter_wire.py >a-counter.py
python3 -B a-counter.py check exact borrow bound >out/toggle.jsonl
wc -l out/{oracle,public,toggle}.jsonl
date -u
