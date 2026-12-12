#!/usr/bin/env bash
# Fresh 655 run directory. Build all arms *before* invoking this script.
set -euo pipefail
export H_CORE=168
first=ship
second=carry
if [[ ${1:-} == ledger ]]; then first=carry; second=ledger; fi
arms=base,head,aa,$first
versions="head $first"
builtin=head-builtin,aa,$first-builtin
events=head-builtin,$first-builtin
if [[ ${1:-} == combined || ${1:-} == ledger ]]; then
  arms+=,$second
  versions+=" $second"
  builtin+=,$second-builtin
  events+=,$second-builtin
fi
# Shift the existing H TCP affinities (including its /proc/stat labels) by the same 136 CPUs.
grep -q '32,34,36,38' tcp/run.py
sed -i 's/32,34,36,38/168,170,172,174/g; s/40,56/176,192/g; s/cpu32/cpu168/g; s/cpu34/cpu170/g; s/cpu36/cpu172/g; s/cpu38/cpu174/g' tcp/run.py
for arm in base $versions; do
  for flavor in direct builtin; do test -x bin/$arm-$flavor; done
  test -x bin/native-$arm-builtin
  test -x "$arm/target-builtin/release/nazo-state-server"
  ln -s "../../$arm/target-builtin/release/nazo-state-server" "tcp/bin/$arm"
done
for arm in $versions; do test -x bin/commands-$arm-builtin; done
ln -s head tcp/bin/aa
test -x tcp/client
test -f libevents.so
for f in final finalA finalAPI finalTCP finalTCP4 finalEvents; do test ! -e "$f.jsonl"; done
date -u
python3 run.py "$arms" direct,builtin all 6 3 > final.jsonl
date -u
python3 arun.py "base-builtin,$builtin" native 6 1 all > finalA.jsonl
date -u
(cd tcp; python3 panel2.py "$arms" 1 012345 > ../finalTCP.jsonl)
date -u
python3 tcp4.py "$arms" 6 1 > finalTCP4.jsonl
date -u
python3 arun.py "$builtin" commands,request 6 1 all > finalAPI.jsonl
date -u
python3 arun.py "base-builtin,$events" native 1 events all > finalEvents.jsonl
taskset -c 168-175 python3 memory_wire.py $versions > wire.jsonl
if [[ ${1:-} == combined || ${1:-} == ledger ]]; then
  test ! -e finalTCP1.jsonl
  sed -e 's/^    n = 4$/    n = 1/' -e "s/^    cells = .*/    cells = ['mixed50', 'push']/" tcp4.py >tcp1.py
  python3 tcp1.py "$arms" 6 1 >finalTCP1.jsonl
fi
wc -l final*.jsonl
date -u
echo complete
