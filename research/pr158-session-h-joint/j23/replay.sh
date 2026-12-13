#!/bin/bash
# Independent clean working directory, after iqu J22.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir clock23
cd clock23
cp "$tools"/{stage.sh,shape.py,SCOPE.md} .
taskset -c 143-150 bash stage.sh
taskset -c 143-150 bash stage.sh build
cp "$tools"/{time.sh,elf.py,meter23.py} .
taskset -c 143-150 bash time.sh
