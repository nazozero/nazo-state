#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR H_FOCUS
test "$(cat staged)" = 0
test ! -e out/service.jsonl
case "$1" in
build)
    source function.sh
    build full >out/release-full.log 2>&1
    for a in twin still plain both memo;do ln -s full "tcp/bin/$a";done
    rustc --edition=2024 -O --crate-type cdylib sample.rs --extern libc="$(find anchor/target-builtin/release/build/libc -name 'liblibc-*.rlib' -print -quit)"
    ln -s ../libsample.so tcp/libsample.so
    sha256sum *.sh *.rs *.py *.md *.so tcp/*.py tcp/client tcp/bin/* >out/links.txt
    echo 0 >built;;
guard)
    test "$(cat built)" = 0
    sha256sum --quiet -c out/links.txt
    python3 -B wire.py anchor full twin memo still plain both >out/current.jsonl
    H_FOCUS=memo python3 -B sections.py full >out/memo.jsonl
    python3 -B code.py anchor full >out/code.jsonl
    echo 0 >gated;;
profile)
    test "$(cat gated)" = 0
    python3 -B samples.py >out/samples.jsonl
    python3 -B ru13.py anchor full still plain both memo >out/measure.jsonl
    python3 -B - <<'PY'
from pathlib import Path
import json
c=list(map(json.loads,Path('out/measure.jsonl').read_text().splitlines()))
assert len(c)==42
for t in c:
    w=t['work']
    if t['size']==64 and t['p']==16:
        v=t['events'][11]/w
        ref=next(vv['events'][11]/w for vv in c if vv['op']==t['op'] and vv['arm']=='full')
        assert abs(ref-v-(2.0 if t['arm'] in ('both','still') else 0.0))<0.10,(t['op'],t['arm'],v,ref)
PY
    echo 0 >checked;;
time)
    test "$(cat checked)" = 0
    sha256sum --quiet -c out/links.txt
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/service.before
    (cd tcp;python3 -B panel2.py full,twin,still,plain,both,memo,anchor,base 1 01236) >out/service.jsonl
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/service.after
    test "$(wc -l <out/service.jsonl)" = 240
    sha256sum out/service.jsonl
    echo 0 >done-service
    echo 0 >timed;date -u;;
*) exit 2;;
esac
