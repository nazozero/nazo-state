#!/bin/bash
# Run from the same CNB hierarchy as J33/J35/J36, only after the prior measurements.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat hold35/timed)" = 0
test "$(cat cost36/timed)" = 0
mkdir string37;cd string37
cp "$tools"/{SCOPE.md,build.sh,extra.rs,guard.sh,preflight.sh,typed.py,network.py,link.sh,plan.py,time.sh} .
bash build.sh
echo 0 >build.rc
bash guard.sh
echo 0 >guard.rc
bash preflight.sh
echo 0 >prep.rc
bash link.sh
bash time.sh
echo 0 >rc
