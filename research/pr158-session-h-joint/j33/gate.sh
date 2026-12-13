#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_COMPENSATION_COST RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat linked)" = 0
test ! -e checked
sha256sum --quiet -c out/links.txt
for a in local anchor base;do python3 -B identity.py "$a" |cmp - out/"$a".tree;done
python3 -B memory_wire.py anchor local >out/oracle.jsonl
python3 -B capacity.py >out/capacity.jsonl
# Validate the modified driver as an oracle independent from timing.
(cd tcp; python3 -B ../wire.py smoke)>out/smoke.jsonl
test "$(wc -l <out/smoke.jsonl)" = 8
echo 0 >checked
date -u
