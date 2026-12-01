#!/bin/bash
set -euo pipefail
work=${R33_BUILD_ROOT:-/dev/shm/n33-panel}
t=${R33_RUST_BIN:-/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin}
rlibdir="$work/warmtarget/release/build"
mkdir -p "$work/direct"
depdirs=()
for d in "$rlibdir"/*/*/out; do depdirs+=(-L "dependency=$d"); done
extern_crate() {
    local source=("$rlibdir/${1//_/-}"/*/out/"lib${1}"-*.rlib)
    if ! test -f "${source[0]}"; then source=("$rlibdir/$1"/*/out/"lib${1}"-*.rlib); fi
    printf '%s' "${source[0]}"
}
"$t/rustc" --edition 2024 --crate-type=bin --crate-name r33_split -C opt-level=3 -C codegen-units=1 -C linker-plugin-lto -C debuginfo=2 -C link-arg=-fuse-ld=lld -C link-arg=-Wl,--thinlto-jobs=1 -C link-arg=-Wl,--lto-O3 "${depdirs[@]}" \
    --extern "nazo_state=$work/direct/libnazo_state_r33.rlib"  \
     --extern "libc=$(extern_crate libc)" --extern "serde_json=$(extern_crate serde_json)" \
    "$(dirname "$0")/main.rs" -o "${R33_SPLIT_BINARY:-/dev/shm/n33-panel/direct/r33-split}"
