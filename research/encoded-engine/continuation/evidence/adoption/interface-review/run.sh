#!/usr/bin/env bash
set -eu
# Pass the base and final fixed-clock builds' debug/build directories and an empty work directory.
src=$(cd "$(dirname "$0")" && pwd)
base=$1
final=$2
work=$3
mkdir "$work"
compile() {
    local dirs=$1
    local side=$2
    local opts=()
    local rlib
    rlib=$(find "$dirs" -name 'libnazo_state-*.rlib' -print -quit)
    while read -r dir; do opts+=(-L "dependency=$dir"); done < <(find "$dirs" -type d -name out)
    if [[ "$side" == legacy ]]; then opts+=(--cfg legacy); fi
    rustc --edition 2024 "$src/boundary.rs" --extern "nazo_state=$rlib" "${opts[@]}" -o "$work/$side"
}
compile "$base" legacy
compile "$final" candidate
"$work/legacy" "$work" seed
python3 - "$work/ambiguous/state.wal" <<'PY'
import pathlib,sys,zlib
w=pathlib.Path(sys.argv[1]).read_bytes()
p=bytes.fromhex('01 00 01 02 01 78 00')
assert w.endswith(len(p).to_bytes(8,'little')+((2**64-1)^len(p)).to_bytes(8,'little')+zlib.crc32(p).to_bytes(4,'little')+p)
print('ambiguous checked frame payload:',p.hex(' '))
PY
"$work/candidate" "$work" candidate
"$work/legacy" "$work" reopen
