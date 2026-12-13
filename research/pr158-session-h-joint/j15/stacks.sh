#!/bin/bash
# Run from a peer of frame and track. End all timed runs before this.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
(cat frames.rs;echo;cat ../sq6-q/ru_extra.rs;echo;cat ../sq6-q/clock.rs)>assembled.rs
rustfmt --edition 2024 assembled.rs
rustc --edition 2024 -O --crate-type cdylib assembled.rs -o libframes.so --extern libc="$(find ../anchor/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
sha256sum trace.py assembled.rs libframes.so ../frame/tcp/bin/{base,anchor,joint} >trace.id
taskset -c 176 python3 -B trace.py base anchor joint >events.jsonl
wc -cl events.jsonl
sha256sum events.jsonl
cat trace.id
