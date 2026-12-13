#!/bin/bash
# Run after j10/replay.sh iqu on a matching host.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir line
cd line
cp "$tools"/{stage,run,verify,timed}.sh "$tools"/../j11/make.py .
bash stage.sh
taskset -c 143-150 bash run.sh
