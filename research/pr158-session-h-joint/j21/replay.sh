#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir fold
cd fold
cp "$tools"/{stage.sh,shape.py,checks.rs,time.sh} "$tools"/../j20/observe_edge.py .
taskset -c 143-150 bash stage.sh
taskset -c 143-150 bash time.sh
