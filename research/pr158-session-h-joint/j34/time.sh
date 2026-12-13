#!/bin/bash
set -euo pipefail
test "$(cat ../joint33/built-anchor)" = 0
test "$(cat built)" = 0
test ! -e out/short.jsonl
sha256sum --quiet -c out/links.txt
python3 -B plan.py|cmp - out/plan.txt
test "$(wc -l <out/plan.txt)" = 480
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.before
python3 -B cases.py 144 native >out/short.jsonl
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.after
test "$(wc -l <out/short.jsonl)" = 480
sha256sum out/short.jsonl
echo 0 >done-short
echo 0 >timed
date -u
