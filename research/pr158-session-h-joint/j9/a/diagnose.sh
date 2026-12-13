#!/bin/bash
# No results here are timings. Keep session counters and SIGPROF separate from acceptance.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat qualified)" = 0
test "$(cat ../sq6-r1/finished)" = 0
if [ "$1" = count ];then
    mkdir j1
    ln -s ../tcp j1/tcp
    ln -s ../sq6-q/libhru.so libhru.so
    ln -s ../libhru.so j1/libhru.so
    cp ../sq6-q/ru13.py .
    sed -e 's/10Q/13Q/g;s/,80,0/,104,0/g' session_panel.py >emb13.py
    ln -s ../../../sq6-r1/tcp/bin/head tcp/bin/head
    test -x tcp/bin/base
    sha256sum libhru.so ru13.py emb13.py >out/counters.id
    python3 -B ru13.py exact borrow threaded bound >out/netcounts.jsonl
    python3 -B emb13.py counters exact,borrow,threaded,bound 1 >out/calls.jsonl
    cd ../sq6-q
    for a in head leaf base;do ln -s "../../../sq6-r1/tcp/bin/$a" "tcp/bin/$a";done
    sha256sum libhru.so hru.rs ru13.py >out/counters.id
    python3 -B ru13.py base head leaf fixed >out/netcounts.jsonl
    sed 's/{176}/{40}/' emb13.py >sp13.py
    python3 -B sp13.py counters fixed,thread,owner,front 1 >out/calls.jsonl
elif [ "$1" = profile ];then
    rustc --edition 2024 -O --crate-type cdylib ../sq6-q/sample.rs --extern libc="$(find actual/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
    ln -s ../libsample.so tcp/libsample.so
    sed "s|split('/h158/emb/')\[-1\]|split('/h158/sq6-r1/')[-1].split('/h158/sq6-a/')[-1]|" ../sq6-p/profile1.py >profile-a.py
    grep -Fq "split('/h158/sq6-a/')" profile-a.py
    sha256sum ../sq6-q/sample.rs libsample.so profile-a.py >out/profiles.id
    python3 -B profile-a.py base head exact bound >out/profiles.jsonl
else exit 1;fi
wc -l out/*.jsonl
date -u
