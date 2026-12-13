#!/bin/bash
# Run after J27, J33 and H35 in a fresh CNB directory using the 144/146/148/150 plan.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test -e hold35/timed
mkdir cost36;cd cost36
cp "$tools"/{profile.sh,sample.py,DESIGN.md,SCOPE.md,build.sh,change.py,oracle.rs,width.py,plan.py,gate.sh,time.sh} .
bash profile.sh
echo 0 >profile.rc
bash build.sh
echo 0 >build.rc
bash gate.sh
bash time.sh

echo 0 >rc
