#!/bin/bash
set -euo pipefail
# Run only after all builds and tests are complete and the machine is idle.
export RUSTUP_TOOLCHAIN=1.100.0
unset H158_OBS LD_PRELOAD
test "$(cat built)" = 0
test "$(cat tested)" = 0
test "$(cat ../sq6-r1/finished)" = 0
test -s out/scope/cross.csv
ln -s ../sq6-r1/fixed fixed
ln -s ../../fixed/target-builtin/release/nazo-state-server tcp/bin/fixed
ln -s fixed tcp/bin/self

ln -s ../../sq6-r1/bin/sessions-fixed-builtin bin/sessions-fixed-builtin
cmp tcp/bin/fixed ../sq6-r1/tcp/bin/fixed
cmp bin/sessions-fixed-builtin ../sq6-r1/bin/sessions-fixed-builtin
sha256sum tcp/client tcp/bin/* bin/sessions-* >out/check.shas
taskset -c 176-191 python3 -B observe_wire.py fixed thread owner front >out/oracle.jsonl

date -u
cat /sys/fs/cgroup/cpu/cpu.stat >out/before.txt
d=out/scope
names=fixed,self,thread,owner,front
(cd tcp;python3 -B panel2.py "$names" 1 01234567) >out/service.jsonl
python3 -B report.py out "$names" 01234567 1
python3 -B session_panel.py short "$names" 6 >out/short.jsonl
python3 -B session_panel.py large "$names" 6 >out/large.jsonl
python3 -B panel.py out "$names" short large
python3 -B contrast.py out service,short,large self/fixed,thread/fixed,owner/fixed,front/fixed cross.csv
cat /sys/fs/cgroup/cpu/cpu.stat >out/after.txt
date -u
wc -l out/*.jsonl "$d"/*.jsonl
