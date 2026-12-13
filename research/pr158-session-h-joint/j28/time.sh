#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_COMPENSATION_COST
test "$(cat checked)" = 0
test "$(cat built)" = 0
test ! -e out/short.jsonl
sha256sum --quiet -c out/setup.txt
sha256sum --quiet -c out/links.txt
for a in local anchor base;do python3 -B identity.py "$a"|cmp - out/"$a".tree;done
ln -s anchor bin/parent
python3 -B cases.py "$1" plan >out/plan.txt
test "$(wc -l <out/plan.txt)" = 192
sha256sum *.rs *.py *.sh *.md out/plan.txt >out/schedule.txt
date -u
for m in watch native;do
    if test "$m" = watch;then f=watch;nr=180;else f=short;nr=192;fi
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/"$f".before
    python3 -B cases.py "$1" "$m" >out/"$f".jsonl
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/"$f".after
    test "$(wc -l <out/"$f".jsonl)" = "$nr"
    sha256sum out/"$f".jsonl
    echo 0 >done-"$f"
    date -u
done
echo 0 >timed
