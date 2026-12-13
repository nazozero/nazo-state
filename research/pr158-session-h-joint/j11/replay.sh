#!/bin/bash
# Run after j10/replay.sh pu5. Use the same VM and independent product outputs.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir frame
cd frame
cp "$tools"/{arm,correctness,preflight,timings,serial}.sh "$tools"/{make,positions}.py "$tools"/witness.rs .
taskset -c 134-191 bash preflight.sh
echo 0 >build.rc
taskset -c 134-191 bash serial.sh
python3 -B "$tools/../j10/code.py" anchor read joined order row joint probe inner base >out/code.jsonl
