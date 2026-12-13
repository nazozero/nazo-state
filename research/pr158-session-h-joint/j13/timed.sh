#!/bin/bash
set -euo pipefail
test "$(cat checked)" = 0
unset LD_PRELOAD H_PROFILE_FD H158_OBS CARGO_TARGET_DIR
sha256sum --quiet -c out/links.txt
for t in "$@";do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        service) (cd tcp; python3 -B panel2.py anchor,self,base,joined,joint 1 01234567) >out/service.jsonl ;;
        large|short) python3 -B session_panel.py "$t" anchor,self,joined,joint 6 >"out/$t.jsonl" ;;
        long) python3 -B reader.py timed >out/long.jsonl;;
        *) exit 2;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
