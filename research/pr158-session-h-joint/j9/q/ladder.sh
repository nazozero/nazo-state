#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0;test "$(cat tested)" = 0
unset H158_OBS LD_PRELOAD
mkdir out/scope
date -u
cat /sys/fs/cgroup/cpu/cpu.stat > out/scope/before.txt
python3 -B states.py > out/scope/states.jsonl
d=out/scope
ladder=all,dup,noCPU,noHist,noStats,noProbe,noScope,flag
python3 -B measure.py service >"$d/service.jsonl"
python3 -B report.py "$d" "$ladder" 01234567 1
python3 -B measure.py short >"$d/short.jsonl"
python3 -B panel.py "$d" "$ladder" short
python3 -B contrast.py "$d" service,short dup/all,noCPU/all,noHist/noCPU,noStats/noHist,noProbe/noStats,noScope/noProbe,noScope/all,flag/all cross.csv
date -u
cat /sys/fs/cgroup/cpu/cpu.stat > out/scope/after.txt
