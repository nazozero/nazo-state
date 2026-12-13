#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat checked)" = 0
test "$(cat guard.rc)" = 0
test "$(cat build.rc)" = 0
test ! -e out/observed.jsonl
case "$1" in pu5) core=168;;iqu) core=144;;*) exit 2;;esac
python3 -B plan.py
sha256sum --quiet -c out/links.txt
sha256sum *.py *.sh *.md *.rs {on,off}/{out/plan.txt,*.rs,*.py} >out/tools.txt
for p in on off;do
    date -u
    if test "$p" = on;then panel=observed;else panel=short;fi
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$panel.before
    (cd "$p";python3 -B cases.py "$core" native)>out/$panel.jsonl
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$panel.after
    test "$(wc -l <out/$panel.jsonl)" = 240
    sha256sum out/$panel.jsonl
    echo 0 >"done-$panel"
done
sha256sum --quiet -c out/links.txt
date -u
echo 0 >timed
