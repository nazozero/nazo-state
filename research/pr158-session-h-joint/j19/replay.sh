#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir visit
cp "$tools"/../j16/{stage.sh,time.sh,shape.py} "$tools"/run.sh visit/
cd visit
taskset -c 143-150 bash run.sh
cp "$tools"/{boundary.rs,boundary.sh} "$tools"/../access-clock/{clock_control,lru}.rs "$tools"/../j16/many.rs .
taskset -c 143-150 bash boundary.sh
