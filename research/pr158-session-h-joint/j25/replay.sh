#!/bin/bash
# Use the e7113e8e / self files already verified by pulse22 on this host.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
case "$2" in
    pu5) cpus=134-191 ;;
    iqu) cpus=143-150 ;;
    *) exit 2;;
esac
mkdir solo25
cd solo25
cp "$tools"/{stage.sh,time.sh,shape.py,window.rs,cadence.py,SCOPE.md,CHOICE.md} .
taskset -c "$cpus" bash stage.sh init stamp
taskset -c "$cpus" bash stage.sh build
taskset -c "$cpus" bash time.sh
