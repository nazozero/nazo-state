#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1";mkdir owner31;cd owner31
cp "$tools"/{plan.py,run.sh,layout.rs,change.py,time.sh,SCOPE.md} .
bash run.sh
