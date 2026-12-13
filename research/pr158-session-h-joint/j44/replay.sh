#!/bin/bash
# Run in a fresh child of the original J35 pu5 project directory.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat hold35/rc)" = 0
mkdir totals44
cd totals44
cp "$tools"/{SCOPE.md,change.py,build.sh,guard.sh,compile.sh,motion.rs,motion.py,wire.py,plan.py,link.sh,time.sh,after.sh} .
bash compile.sh
echo 0 >compile.rc
bash after.sh pu5
echo 0 >run.rc
