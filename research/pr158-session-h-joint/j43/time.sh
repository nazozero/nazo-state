#!/bin/bash
set -euo pipefail
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat linked)" = 0
test ! -e out/short.jsonl
sha256sum --quiet -c out/links43.txt
for m in short large long service;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.before
    case "$m" in
      short) n=216; python3 -B session_panel.py "$m" anchor,self,bound 6 >out/$m.jsonl;;
      large) n=108; python3 -B session_panel.py "$m" anchor,self,bound 6 >out/$m.jsonl;;
      long) n=108; python3 -B life.py "$m" anchor,self,bound 6 >out/$m.jsonl;;
      service) n=162; (cd tcp; python3 -B cases.py)>out/$m.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.after
    test "$(wc -l <out/$m.jsonl)" = "$n"
    sha256sum out/$m.jsonl
    echo 0 >"done-$m"
done
date -u
sha256sum --quiet -c out/links43.txt
echo 0 >timed
