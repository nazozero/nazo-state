#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1";mkdir fields32;cd fields32
cp "$tools"/{plan.py,run.sh,layout.rs,shape.rs,change.py,time.sh,SCOPE.md} .
bash run.sh
