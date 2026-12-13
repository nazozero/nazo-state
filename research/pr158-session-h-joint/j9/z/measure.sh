#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0
unset H_COMPENSATION_COST LD_PRELOAD
export H_CORE=32 H_INIT8=1 PYTHONPATH=.
d=out/placement
mkdir "$d"
date -u
sha256sum bin/* watch8.rs driver.rs >"$d/links.txt"
for f in bin/*;do echo "$f";readelf -n "$f"|grep 'Build ID'||echo none;done >"$d/ids.txt"
sed -e 's/hbase same8 delta8 spill8 home8 pock8/exact repeat pulse gap hint both/' -e "s/'hbase'/'exact'/g" watch.py >"$d/watch.py"
python3 -B - "$d" <<'PY'
from pathlib import Path
import sys
s=Path('s8.py').read_text()
i=s.index('    for r in range(6):')
f='    cells=[c for c in cells if c[0]=="byte" and c[3]==64 and c[2]<=4 and c[1] in ("resize","take","set","get","mix")]\n'
(Path(sys.argv[1])/'s8.py').write_text(s[:i]+f+s[i:])
PY
arms=exact,repeat,pulse,gap,hint,both
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/before.txt"
python3 -B "$d/s8.py" watch "$arms" >"$d/watch.jsonl"
python3 -B "$d/watch.py" "$d"
python3 -B "$d/s8.py" direct "$arms" >"$d/screen.jsonl"
python3 -B screen.py "$d" s8.py "$arms" repeat/exact,pulse/exact,gap/exact,hint/exact,both/exact,gap/pulse,hint/pulse,both/gap,both/hint repeat
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/after.txt"
date -u
