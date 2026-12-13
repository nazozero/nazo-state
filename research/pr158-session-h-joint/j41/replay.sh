#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
test "$(cat load39/rc)" = 0
mkdir hint41; cd hint41
cp "$tools"/{SCOPE.md,change.py,checkcode.py,build.sh,link.sh,time.sh,cases.py,drive.sh} .
bash drive.sh
echo 0 >drive.rc
