#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset H158_OBS LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test ! -f out/two-clocks.jsonl
lib="$(find ../sq6-a/exact/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
rustc --edition 2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin two-clocks.rs --extern "libc=$lib" -o clocks
{ sha256sum ../sq6-a/{exact,threaded}/crates/nazo-state-server/src/diagnostics/cpu.rs "$lib" two-clocks.rs clocks;readelf -n clocks |grep 'Build ID'; } >out/two-clocks.id
taskset -c 32 ./clocks >out/two-clocks.jsonl
test "$(wc -l <out/two-clocks.jsonl)" = 18
