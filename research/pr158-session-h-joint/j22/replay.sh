#!/bin/bash
# Reuse the matched J11/J13 joint and anchor binaries, launch on each CNB separately.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
vm="$2"
case "$vm" in
    pu5) cpus=134-191 ;;
    iqu) cpus=143-150 ;;
    *) exit 2;;
esac
mkdir pulse22
cd pulse22
cp "$tools"/{stage.sh,time.sh,shape.py,clock.rs,blocked.rs,drift.rs,controls.sh,tick.rs,steps.rs,SCOPE.md} "$tools"/../j20/observe_edge.py .
taskset -c "$cpus" bash stage.sh "$vm"
# In the original run, the first diagnostic ran during compilation.
# Diagnostics are always separate from timed windows.
bash controls.sh joint
libs=joint/target-builtin/release/build
RUSTUP_TOOLCHAIN=1.100.0 rustc --edition=2024 -O tick.rs --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o bin/tick-before
sha256sum bin/tick-before tick.rs >out/clock-before.id
bin/tick-before >out/loadcheck.jsonl
echo 0 >first.rc
taskset -c "$cpus" bash time.sh "$vm"

if [ "$vm" = iqu ];then
    cp "$tools"/budget.{sh,md} .
    echo 0 >rc
    taskset -c "$cpus" bash budget.sh
fi
