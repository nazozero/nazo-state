#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1";mkdir lookup34;cd lookup34
cp "$tools"/{plan.py,run.sh,layout.rs,shape.rs,change.py,time.sh,SCOPE.md} .
bash run.sh
test "$(cat ../joint33/built-anchor)" = 0
bash time.sh
