#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# After J11 on pu5.
mkdir access
cd access
cp "$tools"/{stage.sh,control.sh,shape.py,many.rs,time.sh} "$tools"/../access-clock/{clock_control,lru}.rs .
taskset -c 134-191 bash stage.sh
echo 0 >ret
taskset -c 134-191 bash control.sh
echo 0 >cw
taskset -c 134-191 bash time.sh
