#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(cd "$1" && pwd)
(cd "$out/base" && git apply "$here/producer-frame.patch")
cd "$out"
python3 build.py base adapter.rs ready --target-dir target --package nazo-state --features fixed-clock
cp "$here/ready-panel.py" "$here/sync-panel.py" "$out/"
sh "$here/sync-build.sh" "$out" "$here/../bench/drivers"
