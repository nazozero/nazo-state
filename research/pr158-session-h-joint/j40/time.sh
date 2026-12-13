#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat passed)" = 0
test "$(cat guard.rc)" = 0
test ! -e out/observed.jsonl
sha256sum --quiet -c out/links40.txt
case "$1" in pu5) core=168;;iqu) core=144;;*) exit 2;;esac
for m in observed short service;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.before
    case "$m" in
      observed) n=240; (cd on;python3 -B cases.py "$core" native)>out/$m.jsonl;;
      short) n=300; (cd off;python3 -B cases.py "$core" native)>out/$m.jsonl;;
      service) n=312; (cd bench/tcp; python3 -B ../wire.py)>out/$m.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.after
    test "$(wc -l <out/$m.jsonl)" = "$n"
    sha256sum out/$m.jsonl
    echo 0 >"done-$m"
done
date -u
sha256sum --quiet -c out/links40.txt
echo 0 >timed
