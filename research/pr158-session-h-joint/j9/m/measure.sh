#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H158_OBS
test "$(cat qualified)" = 0
test ! -e out/service.jsonl
sha256sum -c out/links.txt
date -u
cat /sys/fs/cgroup/cpu/cpu.stat >out/before.txt
sed "s/binary='fixed'/binary='anchor'/" session_panel.py >sp-m.py
tcp=anchor,self,base,read,catalog,combine
emb=anchor,self,read,catalog,combine
(cd tcp; python3 -B panel2.py "$tcp" 1 01234567) >out/service.jsonl
python3 -B report.py out "$tcp" 01234567 1
python3 -B sp-m.py short "$emb" 6 >out/short.jsonl
python3 -B panel.py out "$emb" short
python3 -B contrast.py out service,short self/anchor,anchor/base,read/anchor,catalog/anchor,combine/anchor,combine/catalog,combine/read,combine/base cross.csv
cat /sys/fs/cgroup/cpu/cpu.stat >out/after.txt
wc -l out/*.jsonl
date -u
