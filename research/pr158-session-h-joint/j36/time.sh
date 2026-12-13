#!/bin/bash
set -euo pipefail
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H_FOCUS
test "$(cat build.rc)" = 0
test "$(cat passed)" = 0
sha256sum --quiet -c out/links.txt
sha256sum --quiet -c out/control.txt
test ! -e out/short.jsonl
for p in short large;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$p.before
    if test "$p" = short;then w=.;n=336;else w=wide;n=384;fi
    (cd "$w";python3 -B cases.py 144 native)>out/$p.jsonl
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$p.after
    test "$(wc -l <out/$p.jsonl)" = "$n"
    echo 0 >"done-$p"
    sha256sum out/$p.jsonl
done
date -u;echo 0 >timed
