#!/bin/bash
# One set of panels per host, after release and correctness. Never run against simultaneous builds.
set -euo pipefail
cp ../hold35/{instrument,count}.py .
bash build.sh >build.log 2>&1 & pid=$!
while test ! -f ready;do kill -0 "$pid"||exit 1;sleep 1;done
bash guard.sh >guard.log 2>&1
echo 0 >guard.rc
bash count.sh delta >count.log 2>&1
python3 -B count.py delta >out/count-delta.jsonl
wait "$pid"
echo 0 >build.rc
bash link.sh
bash time.sh iqu
