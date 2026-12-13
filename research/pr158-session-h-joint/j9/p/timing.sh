#!/bin/bash
set -euo pipefail
test "$(cat wire-pass)" = 0
d=out/read
test ! -e "$d/read.jsonl"
date -u
python3 -B r9.py read leaf self pull >"$d/read.jsonl"
python3 -B extras.py "$d" read leaf,self,pull
(cd tcp; python3 -B panel2.py leaf,self,pull,lru 1 01234) >"$d/service.jsonl"
python3 -B report.py "$d" leaf,self,pull,lru 01234 1
python3 -B sp9.py short leaf,self,pull,lru 6 >"$d/short.jsonl"
python3 -B panel.py "$d" leaf,self,pull,lru short
python3 -B contrast.py "$d" service,short self/leaf,pull/leaf,lru/leaf cross.csv
wc -l "$d"/*.jsonl

date -u
