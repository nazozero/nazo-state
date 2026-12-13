#!/bin/bash
# Requires completed J33, J35, J40 and local a5f80385 (pu5 J43 or iqu J39).
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir native45
cd native45
cp "$tools"/{SCOPE.md,plan.py,link.sh,time.sh} .
bash link.sh "$2"
bash time.sh "$2"
echo 0 >rc
