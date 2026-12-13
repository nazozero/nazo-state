#!/bin/bash
# After H35 on pu5; real measurements used the same plans and binaries for the prior arms.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat hold35/rc)" = 0
mkdir owner38;cd owner38
cp "$tools"/{build.sh,change.py,guard.sh,extra.rs,plan.py,time.sh,SCOPE.md} .
sed 's|../acc28/local/|../hold35/reuse/|' "$tools"/../j30/features.py >features.py
bash build.sh
echo 0 >build.rc
bash guard.sh
echo 0 >guard.rc
bash time.sh "$2"
echo 0 >rc
