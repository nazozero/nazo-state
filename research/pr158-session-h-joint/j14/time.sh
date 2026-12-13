#!/bin/bash
set -euo pipefail
test "$(cat ret)" = 0
test "$(cat checked)" = 0
export H_INIT8=1 H_CORE=168
unset H_COMPENSATION_COST LD_PRELOAD
sha256sum --quiet -c out/links.txt
for phase in watch direct;do
    arms=exact,repeat,last,sum,sumlast,gap,slot
    if test "$phase" = watch;then name=watch;else name=screen;arms+=,base;fi
    f=out/$name.jsonl
    test ! -e "$f"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.before"
    python3 -B cases.py "$phase" "$arms" >"$f"
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.after"
    wc -l "$f"
    sha256sum "$f"
    echo 0 >"done-$name"
    date -u
done
