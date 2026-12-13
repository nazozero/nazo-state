#!/bin/bash
set -euo pipefail
bash build.sh >build.log 2>&1 & pid=$!
while test ! -f ready-focus;do kill -0 "$pid" || exit 1;sleep 1;done
bash ../load39/guard.sh focus >guard.log 2>&1
echo 0 >guard.rc
wait "$pid"
echo 0 >build.rc
bash link.sh
bash time.sh
