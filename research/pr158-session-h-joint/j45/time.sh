#!/bin/bash
set -euo pipefail
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
case "$1" in pu5) core=168;;iqu) core=144;;*) exit 2;;esac
test "$(cat linked)" = 0
test ! -e out/short.jsonl
sha256sum --quiet -c out/links45.txt
date -u
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.before
python3 -B cases.py "$core" native >out/short.jsonl
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.after
test "$(wc -l <out/short.jsonl)" = 576
sha256sum out/short.jsonl
echo 0 >done-short
date -u
sha256sum --quiet -c out/links45.txt
echo 0 >timed
