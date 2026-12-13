#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0
test "$(cat ctrl)" = 0
unset LD_PRELOAD H_COMPENSATION_COST
export H_INIT8=1 H_CORE=32 PYTHONPATH=.
d=out/panel
mkdir "$d"
ln -s ../../sq6-x/bin/exact-direct bin/exact-direct
ln -s ../../sq6-p/bin/base-direct bin/base-direct
ln -s exact-direct bin/repeat-direct
sha256sum bin/*-direct >"$d/links.txt"
python3 -B - "$d" <<'PY'
import sys
from pathlib import Path
s=Path('s8.py').read_text()
i=s.index('    for r in range(6):')
keep='    cells=[c for c in cells if c[1]=="take" or (c[0]=="byte" and c[1] in ("get","set","resize","mix") and c[3]==64 and c[2]<=4)]\n'
(Path(sys.argv[1])/'matrix.py').write_text(s[:i]+keep+s[i:])
PY
arms=exact,repeat,narrow,debit,base
date -u
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/before.txt"
python3 -B "$d/matrix.py" direct "$arms" >"$d/screen.jsonl"
python3 -B screen.py "$d" matrix.py "$arms" repeat/exact,narrow/exact,debit/exact,exact/base,narrow/base,debit/base repeat
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/after.txt"
date -u
