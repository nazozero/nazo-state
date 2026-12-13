#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat hint41/drive.rc)" = 0
mkdir slices42; cd slices42
cp "$tools"/{SCOPE.md,change.py,extra.rs,prepare.sh,build.sh,cross.py,contract.rs,link.sh,time.sh,cases.py,drive.sh} .
bash prepare.sh
bash ../load39/guard.sh direct
echo 0 >guard.rc
bash drive.sh
echo 0 >drive.rc
