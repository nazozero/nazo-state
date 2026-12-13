#!/bin/bash
# Existing J35 CNB workspace and host key (pu5 or iqu).
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat hold35/rc)" = 0
mkdir delta40
cd delta40
cp "$tools"/{SCOPE.md,change.py,finish.py,extra.rs,build.sh,guard.sh,count.sh,plan.py,link.sh,wire.py,time.sh} .
cp ../hold35/{instrument,count}.py .
bash build.sh
echo 0 >build.rc
bash guard.sh
echo 0 >guard.rc
bash count.sh delta
python3 -B count.py delta >out/count-delta.jsonl
bash link.sh
bash time.sh "$2"
echo 0 >rc
