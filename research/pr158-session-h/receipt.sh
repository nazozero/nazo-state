#!/bin/bash
set -eu
date -u
uname -srm
rustc -Vv
cargo -V
lscpu | grep -E 'Architecture|Model name|Thread.s. per core|^CPU.s.:|Hypervisor'
grep Cpus_allowed_list /proc/self/status
for i in 32 34 36 38 {40..55}; do echo "$i $(cat /sys/devices/system/cpu/cpu$i/topology/thread_siblings_list)";done
for f in cpu/cpu.cfs_period_us cpu/cpu.cfs_quota_us memory/memory.limit_in_bytes cpu/cpu.stat; do echo "$f"; cat /sys/fs/cgroup/"$f"; done
for d in main pr track note diag combo chain raw lazy; do
  echo "$d"
  git -C "$d" rev-parse HEAD HEAD^{tree}
  git -C "$d" diff |sha256sum
  sha256sum "$d"/Cargo.lock
done
for f in bin/* client libsample.so;do sha256sum "$f"; readelf -n "$f" |grep 'Build ID' || :;done
grep 'test result:' qa.log extra.log |grep -v ' 221 filtered'
tail -2 qa.log
