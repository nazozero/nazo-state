#!/bin/sh
set -eu
# Run in the study crate on Linux. CARGO_HOME or Cargo config may select a local vendor.
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
cc -shared -fPIC -O2 tests/write_eio.c -ldl -o "$base/eio.so"
LD_PRELOAD="$base/eio.so" FAIL_AOF_WRITE_MARKER="$base/arm" cargo test --locked --offline --test errors -- --ignored --exact append_eio_poison_and_reopen --nocapture
