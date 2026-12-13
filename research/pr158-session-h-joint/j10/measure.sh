#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H158_OBS H_COMPENSATION_COST
test "$(cat checked)" = 0
sha256sum --quiet -c out/links.txt
e=anchor,self,carry,local,read,joined,catalog
s=anchor,self,base,carry,local,read,joined,catalog
date -u
for stage in "$@";do
    test ! -e "out/$stage.jsonl"
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$stage.before"
    case "$stage" in
        short|large)
            python3 -B session_panel.py "$stage" "$e" 6 >"out/$stage.jsonl"
            python3 -B panel.py out "$e" "$stage"
            ;;
        service)
            (cd tcp; python3 -B panel2.py "$s" 1 01234567) >out/service.jsonl
            python3 -B report.py out "$s" 01234567 1
            ;;
        long) python3 -B reader.py timed >out/long.jsonl;;
        count) python3 -B ru13.py anchor read carry joined catalog >out/count.jsonl;;
        *) exit 2;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$stage.after"
    sha256sum "out/$stage.jsonl"
    wc -l "out/$stage.jsonl"
    echo 0 >"done-$stage"
    date -u
done
