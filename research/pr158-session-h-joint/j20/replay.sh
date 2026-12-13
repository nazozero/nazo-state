#!/bin/bash
# After J11 on the same pu5 configuration. The saved CPU IDs are specific to this VM.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir layers
cd layers
cp "$tools"/{stage.sh,time.sh,shape.py,pressure.py,observe_edge.py,rotate.py} .
sed "s/if name=='<nazo_state_server::diagnostics::Probe>::'+k/if name in ('<nazo_state_server::diagnostics::Probe>::'+k, '<nazo_state_server::diagnostics::Measurement>::'+k)/" "$tools/../j10/code.py" >code.py
python3 -B pressure.py >queue-before.json
taskset -c 134-191 bash stage.sh
echo 0 >build.rc
taskset -c 134-191 bash time.sh
echo 0 >timed
