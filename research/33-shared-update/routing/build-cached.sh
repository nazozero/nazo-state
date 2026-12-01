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
"$t/rustc" --edition 2024 --crate-type=rlib --crate-name nazo_state_r33 -C opt-level=3 -C linker-plugin-lto -C codegen-units=1 -C debuginfo=2 --cfg 'feature="default"' --cfg 'feature="persistence"' "${depdirs[@]}" \
    --extern "hashbrown=$(extern_crate hashbrown)" --extern "parking_lot=$(extern_crate parking_lot)" \
    --extern "crc32fast=$(extern_crate crc32fast)" --extern "serde=$(extern_crate serde)" --extern "postcard=$(extern_crate postcard)" \
    "$work/base/src/lib.rs" -o "$work/direct/libnazo_state_r33.rlib"
"$t/rustc" --edition 2024 --crate-type=bin --crate-name r33_routing -C opt-level=3 -C codegen-units=1 -C linker-plugin-lto -C debuginfo=2 -C link-arg=-fuse-ld=lld -C link-arg=-Wl,--thinlto-jobs=1 -C link-arg=-Wl,--lto-O3 "${depdirs[@]}" \
    --extern "nazo_state=$work/direct/libnazo_state_r33.rlib" --extern "kevy_embedded=$(extern_crate kevy_embedded)" \
    --extern "kevy_hash=$(extern_crate kevy_hash)" --extern "libc=$(extern_crate libc)" --extern "serde_json=$(extern_crate serde_json)" \
    "$work/base/acceptance/r33-routing.rs" -o "$work/direct/r33-routing"
