#!/bin/bash
# Supplemental same-ELF control after observing the scheduler, no change to the timed application.
set -euo pipefail
test "$(cat relinked)" = 0
test -s out/scope/cross.csv
d=out/placement
mkdir "$d"
unset LD_PRELOAD H158_OBS
date -u
sed -e 's/all,dup,noCPU,noHist,noStats,noProbe,noScope,flag/all,dup,noCPU,noScope/' \
    -e 's/ids=list(range(8))/ids=list(range(6))/' \
    -e 's/from run import run,panel/from tcp.run import run,panel/' measure.py >measure2.py
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/before.txt"
sha256sum tcp/bin/meter bin/sessions-meter-builtin tcp/{client,run.py} measure2.py >"$d/identity"
arms=all,dup,noCPU,noScope
python3 -B measure2.py service >"$d/service.jsonl"
python3 -B report.py "$d" "$arms" 012345 1
python3 -B measure2.py short >"$d/short.jsonl"
python3 -B panel.py "$d" "$arms" short
python3 -B contrast.py "$d" service,short dup/all,noCPU/all,noScope/noCPU,noScope/all cross.csv
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/after.txt"
wc -l "$d"/*.jsonl
date -u
