#!/bin/bash
# Rebuild on pu5 after J16 clock tests and J22. Never time under compilation.
set -euo pipefail
tools=$(cd "$(dirname "$0")" && pwd)
cd "$1"
mkdir age24
cd age24
cp "$tools"/{SCOPE.md,age.rs,pilot.rs,stage.sh,shape.py} .
export RUSTUP_TOOLCHAIN=1.100.0
libs=../pulse22/anchor/target-builtin/release/build
rustc --edition=2024 -C opt-level=3 -C codegen-units=1 pilot.rs --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o pilot
mkdir -p out
sha256sum pilot pilot.rs age.rs >out/pilot.id
taskset -c 144 ./pilot >out/pilot.jsonl
taskset -c 134-191 bash stage.sh
cp "$tools"/{gate.sh,edge.sh,edge.rs,stable.rs,stable.sh,stable.py,ELIGIBILITY.md,time.sh,live.py} .
taskset -c 134-191 bash gate.sh
echo 0 >cw
bash edge.sh coarse
taskset -c 134-191 bash stable.sh
taskset -c 134-191 bash time.sh
