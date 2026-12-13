#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# After J13 on iqu. Serialize large compiler jobs within the 16 GiB budget.
mkdir relay
cd relay
cp "$tools"/{stage.sh,shape.py,time.sh} .
sed 's/2>\&1 \&pids+=("\$!")/2>\&1/' stage.sh >serial.sh
grep -q '2>\&1$' serial.sh
taskset -c 143-150 bash serial.sh
echo 0 >ret
taskset -c 143-150 bash time.sh
echo 0 >timed
