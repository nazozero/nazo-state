#!/bin/bash
# After J24 on iqu.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir parts27
cd parts27
cp "$tools"/{SCOPE.md,shape.py,wire.py,stage.sh,run.sh,samples.py} .
taskset -c 143-150 bash stage.sh
python3 -B wire.py anchor
for s in build guard profile time;do taskset -c 143-150 bash run.sh "$s";done
