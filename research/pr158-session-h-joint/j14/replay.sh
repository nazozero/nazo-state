#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
# After J12 in the same fresh root.
test "$(cat usage/timed)" = 0
echo 0 >usage/conclusion
mkdir track
cd track
cp "$tools"/{shape.py,stage.sh,build.sh,time.sh} .
bash stage.sh
taskset -c 134-191 bash build.sh
echo 0 >ret
taskset -c 134-191 bash time.sh
