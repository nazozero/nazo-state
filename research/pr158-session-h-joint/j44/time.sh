#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat passed)" = 0
test "$(cat guard.rc)" = 0
test ! -e out/long.jsonl
sha256sum --quiet -c out/links44.txt
case "$1" in pu5) core=168;;iqu) core=144;;*) exit 2;;esac
for r in 0 1 2 3 4 5;do
    if ((r%2));then arms='local self anchor';else arms='anchor self local';fi
    for a in $arms;do taskset -c "$core" "bin/levels-$a" "$a" "$r";done
done >out/levels.jsonl
test "$(wc -l <out/levels.jsonl)" = 180
for m in long short;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.before
    case "$m" in
      long) n=144; python3 -B motion.py "$core">out/$m.jsonl;;
      short) n=180; (cd off;python3 -B cases.py "$core" native)>out/$m.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.after
    test "$(wc -l <out/$m.jsonl)" = "$n"
    sha256sum out/$m.jsonl
    echo 0 >"done-$m"
done
date -u
sha256sum --quiet -c out/links44.txt
echo 0 >timed
