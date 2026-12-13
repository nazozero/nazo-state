#!/bin/bash
set -euo pipefail
test "$(cat checked)" = 0
unset LD_PRELOAD H158_OBS H_REGISTER H_PROFILE_FD CARGO_TARGET_DIR
sha256sum --quiet -c out/links.txt
tcp=anchor,self,read,joined,order,row,joint,probe,inner,base
emb=${tcp%,base}
for t in "$@";do
    test ! -e "out/$t.jsonl"
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.before"
    case "$t" in
        positions) python3 -B positions/panel.py anchor,order >out/positions.jsonl;;
        service) (cd tcp;python3 -B panel2.py "$tcp" 1 01234567) >out/service.jsonl;;
        short|large) python3 -B session_panel.py "$t" "$emb" 6 >"out/$t.jsonl";;
        long) sed -e "s/\],3)/],len(['anchor','self','read']))/" -e "s/'anchor','self','read'/'anchor','self','read','row','joint','inner'/g" ../reader.py >reader.py
             grep -Fq "len(['anchor','self','read','row','joint','inner'])" reader.py
             python3 -B reader.py timed >out/long.jsonl;;
        *) exit 2;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >"out/$t.after"
    wc -l "out/$t.jsonl"
    sha256sum "out/$t.jsonl"
    echo 0 >"done-$t"
    date -u
done
