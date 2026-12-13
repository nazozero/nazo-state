#!/bin/bash
set -euo pipefail
test "$(cat qualified)" = 0
unset H158_OBS LD_PRELOAD
export H_INIT8=1 H_CORE=168 PYTHONPATH=.
test ! -e out/nat
mkdir out/nat
ln -s hbase-direct bin/same8-direct
ln -s w8-hbase bin/w8-same8
sha256sum bin/*-direct >out/nat/links.txt
sha256sum bin/w8-* watch8.rs driver.rs >out/nat/watch-links.txt
for f in bin/w8-* bin/*-direct;do echo "$f"; readelf -n "$f"|grep 'Build ID' || echo none;done >out/nat/ids.txt
cp s8.py out/nat/
sed -e 's/hbase same8 delta8 spill8 home8 pock8/hbase same8 head fold/' -e 's/== 396/== 264/' watch.py >out/nat/watch.py
date -u
cat /sys/fs/cgroup/cpu/cpu.stat >out/nat/before.txt
python3 -B s8.py watch hbase,same8,head,fold >out/nat/watch.jsonl
python3 -B out/nat/watch.py out/nat
date -u
python3 -B s8.py direct hbase,same8,base,head,fold >out/nat/screen.jsonl
python3 -B screen.py out/nat s8.py hbase,same8,base,head,fold hbase/base,same8/hbase,head/base,hbase/head,fold/hbase,fold/base same8
cat /sys/fs/cgroup/cpu/cpu.stat >out/nat/after.txt
date -u
