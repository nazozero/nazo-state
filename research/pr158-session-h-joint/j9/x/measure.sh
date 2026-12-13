#!/bin/bash
set -euo pipefail
test "$(cat ready)" = 0
unset LD_PRELOAD H_COMPENSATION_COST
export H_INIT8=1 H_CORE=32 PYTHONPATH=.
d=out/live
mkdir "$d"
ln -s exact-direct bin/repeat-direct
ln -s charge-direct bin/skipped-direct
ln -s ../../sq6-p/bin/base-direct bin/base-direct
ln -s w8-exact bin/w8-repeat
date -u
sha256sum bin/*-direct >"$d/links.txt"
sha256sum bin/w8-* watch8.rs driver.rs >"$d/watch-links.txt"
for f in bin/w8-* bin/*-direct;do echo "$f";readelf -n "$f"|grep 'Build ID'||echo none;done >"$d/ids.txt"
sed -e 's/hbase same8 delta8 spill8 home8 pock8/actual exact repeat merged pulse/' -e 's/== 396/== 330/' -e "s/'hbase'/'exact'/g" watch.py >"$d/watch.py"
sed '/^            print(json.dumps(run/i\            if a=="skipped":os.environ["H_COMPENSATION_COST"]="1"\n            else:os.environ.pop("H_COMPENSATION_COST",None)' s8.py >"$d/s8.py"
grep -q 'if a=="skipped"' "$d/s8.py"
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/before.txt"
python3 -B "$d/s8.py" watch actual,exact,repeat,merged,pulse >"$d/watch.jsonl"
python3 -B "$d/watch.py" "$d"
date -u
arms=exact,repeat,actual,merged,pulse,base,charge,skipped
python3 -B "$d/s8.py" direct "$arms" >"$d/screen.jsonl"
python3 -B screen.py "$d" s8.py "$arms" repeat/exact,actual/base,exact/actual,exact/base,merged/exact,pulse/exact,pulse/merged,pulse/base,skipped/charge,charge/exact,skipped/base repeat
cat /sys/fs/cgroup/cpu/cpu.stat >"$d/after.txt"
date -u
