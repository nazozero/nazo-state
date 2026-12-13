#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H158_OBS
for a in anchor read catalog combine;do
    python3 -B identity.py "$a" |cmp - "out/$a.tree"
    test -x tcp/bin/"$a"
    test -x bin/sessions-"$a"-builtin
done
sed -i 's|actual/tools/redis_compat|anchor/tools/redis_compat|;s|thread/tools/redis_compat|anchor/tools/redis_compat|' public.py
ln -s anchor tcp/bin/self
ln -s ../../../sq6-r1/tcp/bin/base tcp/bin/base
ln -s sessions-anchor-builtin bin/sessions-self-builtin
sha256sum tcp/bin/* bin/sessions-* tcp/client tcp/{run,panel2}.py sessions.rs >out/links.txt
taskset -c 32-55 python3 -B observe_wire.py anchor read catalog combine >out/oracle.jsonl
taskset -c 32-55 python3 -B public.py anchor read catalog combine >out/public.jsonl
python3 -B client-view.py anchor read catalog combine >out/client-view.jsonl
python3 -B sections.py anchor read catalog combine >out/sections.jsonl
sed "s/src='hbase'/src='anchor'/" ../sq6-p/counter_wire.py >m-counter.py
python3 -B m-counter.py check read catalog combine >out/toggle.jsonl
wc -l out/{oracle,public,toggle,sections}.jsonl
date -u
