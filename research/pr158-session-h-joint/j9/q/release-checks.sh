#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H158_OBS
# Both counters always pass through, except for the specific unavailable
# thread CPU clock in the disposable fallback validation child.
sed 's/libc::CLOCK_THREAD_CPUTIME_ID => count(10,1),/libc::CLOCK_THREAD_CPUTIME_ID => {count(10,1); unsafe {*libc::__errno_location()=libc::EINVAL;} return -1;},/' hru.rs >deny.rs
grep -q 'count(10,1);.*libc::EINVAL' deny.rs
rustc --edition 2024 -O --crate-type cdylib deny.rs --extern libc="$(find meter/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
sha256sum libdeny.so deny.rs >out/denied.id
taskset -c 24-31 python3 -B public.py thread owner front >out/public.jsonl
wc -l out/public.jsonl
