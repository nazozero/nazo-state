#!/bin/bash
set -euo pipefail
test "$(cat built)" = 0
unset H_COMPENSATION_COST LD_PRELOAD
export H_INIT8=1 H_CORE=168
sha256sum --quiet -c out/links.txt
for phase in watch direct;do
    date -u
    arms=exact,repeat,pulse,gap,hint,both
    if test "$phase" = watch;then name=watch;else arms+=,base;name=screen;fi
    f=out/$name.jsonl
    test ! -e "$f"
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.before"
    python3 -B cases.py "$phase" "$arms" >"$f"
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$name.after"
    wc -l "$f"
    sha256sum "$f"
    echo 0 >"done-$name"
    date -u
done
