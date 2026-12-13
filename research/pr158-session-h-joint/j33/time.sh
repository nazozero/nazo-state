#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_COMPENSATION_COST H_PROFILE_FD
case "$1" in pu5) c=168 ;; iqu) c=144 ;; *) exit 2 ;; esac
test "$(cat checked)" = 0
test "$(cat guard-ok)" = 0
test ! -e out/levels.jsonl && test ! -e out/short.jsonl
sha256sum --quiet -c out/links.txt
python3 -B plan.py | cmp - out/plan.txt
date -u
for r in 0 1 2 3 4 5;do
    if ((r%2));then arms='local self anchor';else arms='anchor self local';fi
    for a in $arms;do taskset -c "$c" "bin/levels-$a" "$a" "$r";done
done >out/levels.jsonl
test "$(wc -l <out/levels.jsonl)" = 180
for m in watch short service;do
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/"$m".before
    case "$m" in
        short) expected=432;python3 -B cases.py "$c" native >out/short.jsonl;;
        watch) expected=180;python3 -B cases.py "$c" watch >out/watch.jsonl;;
        service) expected=234;(cd tcp;python3 -B ../wire.py) >out/service.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/"$m".after
    test "$(wc -l <out/"$m".jsonl)" = "$expected"
    sha256sum out/"$m".jsonl
    echo 0 >"done-$m"
    date -u
done
echo 0 >timed
