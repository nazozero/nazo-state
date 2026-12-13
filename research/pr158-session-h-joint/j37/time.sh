#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat passed)" = 0
test ! -e out/short.jsonl
sha256sum --quiet -c out/links37.txt
for p in short large service;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$p.before
    case "$p" in
        short) n=360; python3 -B cases.py 144 native >out/short.jsonl;;
        large) n=180; (cd wide;python3 -B cases.py 144 native)>out/large.jsonl;;
        service) n=390;(cd tcp;python3 -B network.py)>out/service.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$p.after
    test "$(wc -l <out/$p.jsonl)" = "$n"
    sha256sum out/$p.jsonl
    echo 0 >"done-$p"
done
date -u;echo 0 >timed
