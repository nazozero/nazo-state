#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
mkdir -p j1
ln -sfT ../tcp j1/tcp
(cat events.rs;echo;cat ru_extra.rs;echo;cat clock.rs)>hru.rs
rustc --edition 2024 -O --crate-type cdylib hru.rs --extern libc="$(find meter/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
ln -sfT ../libhru.so j1/libhru.so
# j1/tcp is a symlink. Resolve from the actual tcp/ directory.
sed -e 's/10Q/13Q/g;s/,80,0/,104,0/g' ru_tcp.py >ru13.py
sed -e 's/10Q/13Q/g;s/,80,0/,104,0/g' session_panel.py >emb13.py
if [ "$1" = prepare ];then exit;fi
for a in head leaf prior base;do ln -sfT "../../../sq6-r1/tcp/bin/$a" "tcp/bin/$a"; done
python3 -B ru13.py base head leaf fixed thread owner front >out/netcounts.jsonl
python3 -B emb13.py counters fixed,thread,owner,front 1 >out/calls.jsonl
for a in all dup noCPU noHist noStats noProbe noScope flag;do
    H158_OBS="$a" python3 -B emb13.py counters meter 1 |sed "s/\"meter\"/\"$a\"/g"
done >out/scope/counts.jsonl
sha256sum libhru.so hru.rs >out/counters.id
