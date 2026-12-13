#!/bin/bash
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1";mkdir cost30;cd cost30
cp "$tools"/{plan.py,run.sh,features.py,change.py,time.sh,SCOPE.md} .
bash run.sh
