#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS
libs=joint/target-builtin/release/build
rustc --edition=2024 -O drift.rs --extern libc="$(find "$libs/libc" -name 'liblibc-*.rlib'|head -1)" -o bin/drift
sha256sum drift.rs bin/drift >out/shadow.id
bin/drift >out/shadow.jsonl
sed -e 's/sessions.rs/blocked.rs/' -e 's@bin/sessions-@bin/blocked-@g' -e 's/-C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin/-C opt-level=1/' sessions_link.sh >link-control.sh
for arm in "$@";do
    bash link-control.sh "$arm" builtin commands >"out/blocked-$arm.id"
    timeout 20 "bin/blocked-$arm-builtin" "$arm" >"out/blocked-$arm.jsonl"
done
