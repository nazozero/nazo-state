#!/bin/bash
# After J12 on pu5.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir lane26
cd lane26
cp "$tools"/{SCOPE.md,edge.rs,scan.rs,control.py,prepare.sh,run.sh} .
bash prepare.sh
bash run.sh build
bash run.sh time
