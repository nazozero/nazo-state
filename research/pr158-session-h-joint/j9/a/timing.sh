#!/bin/bash
set -euo pipefail
unset H158_OBS H_COMPENSATION_COST LD_PRELOAD
test "$(cat qualified)" = 0
test "$(cat ../sq6-r1/finished)" = 0
ln -s exact tcp/bin/self
ln -s ../../../sq6-r1/tcp/bin/base tcp/bin/base
sed "s/binary='fixed'/binary='exact'/" session_panel.py >sp-a.py
cmp tcp/bin/base ../sq6-r1/tcp/bin/base
cmp tcp/bin/self tcp/bin/exact
sha256sum -c out/links.txt
date -u
cat /sys/fs/cgroup/cpu/cpu.stat >out/before.txt
tcp=exact,self,base,actual,threaded,borrow,bound
emb=exact,self,actual,threaded,borrow,bound
(cd tcp; python3 -B panel2.py "$tcp" 1 01234567) >out/service.jsonl
python3 -B report.py out "$tcp" 01234567 1
python3 -B sp-a.py short "$emb" 6 >out/short.jsonl
python3 -B sp-a.py large "$emb" 6 >out/large.jsonl
python3 -B panel.py out "$emb" short large
python3 -B slowbench.py tcp "$emb" full >out/slow.jsonl
python3 -B slowreport.py out "$emb"
python3 -B contrast.py out service,short,large,slow self/exact,exact/actual,actual/base,exact/base,threaded/exact,borrow/exact,bound/threaded,bound/borrow,bound/exact,bound/base,borrow/base,threaded/base cross.csv
cat /sys/fs/cgroup/cpu/cpu.stat >out/after.txt
wc -l out/*.jsonl
date -u
