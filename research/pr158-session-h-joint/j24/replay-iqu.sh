#!/bin/bash
# After J19 and J22 on iqu, in a separate empty directory.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir age24
cd age24
cp "$tools"/{SCOPE.md,ELIGIBILITY.md,IQU.md,stage.sh,gate.sh,edge.sh,edge.rs,stable.rs,stable.sh,stable.py,time.sh,live.py,age.rs,pilot.rs,verify-iqu.sh} .
taskset -c 143-150 bash verify-iqu.sh build
taskset -c 143-150 bash verify-iqu.sh time
