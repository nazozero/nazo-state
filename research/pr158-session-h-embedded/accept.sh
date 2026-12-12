#!/usr/bin/env bash
# Fresh 655 run directory. Build all arms *before* invoking this script.
set -euo pipefail
export H_CORE=168
# Shift the existing H TCP affinities (including its /proc/stat labels) by the same 136 CPUs.
grep -q '32,34,36,38' tcp/run.py
sed -i 's/32,34,36,38/168,170,172,174/g; s/40,56/176,192/g; s/cpu32/cpu168/g; s/cpu34/cpu170/g; s/cpu36/cpu172/g; s/cpu38/cpu174/g' tcp/run.py
for arm in base head ship; do
  for flavor in direct builtin; do test -x bin/$arm-$flavor; done
  test -x bin/native-$arm-builtin
  test -x "$arm/target-builtin/release/nazo-state-server"
  ln -s "../../$arm/target-builtin/release/nazo-state-server" "tcp/bin/$arm"
done
for arm in head ship; do test -x bin/commands-$arm-builtin; done
ln -s head tcp/bin/aa
test -x tcp/client
test -f libevents.so
for f in final finalA finalAPI finalTCP finalTCP4 finalEvents; do test ! -e "$f.jsonl"; done
date -u
python3 run.py base,head,aa,ship direct,builtin all 6 3 > final.jsonl
date -u
python3 arun.py base-builtin,head-builtin,aa,ship-builtin native 6 1 all > finalA.jsonl
date -u
(cd tcp; python3 panel2.py base,head,aa,ship 1 012345 > ../finalTCP.jsonl)
date -u
python3 tcp4.py base,head,aa,ship 6 1 > finalTCP4.jsonl
date -u
python3 arun.py head-builtin,aa,ship-builtin commands,request 6 1 all > finalAPI.jsonl
date -u
python3 arun.py base-builtin,head-builtin,ship-builtin native 1 events all > finalEvents.jsonl
taskset -c 168-175 python3 memory_wire.py head ship > wire.jsonl
wc -l final*.jsonl
date -u
echo complete
