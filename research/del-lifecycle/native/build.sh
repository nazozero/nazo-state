#!/bin/bash
set -euo pipefail
cd /tmp/del-lifecycle-21101
mkdir -p source evidence
tar xf base.tar -C source
mkdir -p source/examples
cp probe.rs source/examples/del-lifecycle.rs
cd source
cp src/store.rs ../baseline-store.rs
python3 ../instrument.py
(diff -u --label a/src/store.rs --label b/src/store.rs ../baseline-store.rs src/store.rs > ../evidence/observation.patch || test "$?" -eq 1)
{
 rustc -Vv
 cargo -V
 uname -a
 taskset -pc $$
 sha256sum Cargo.toml Cargo.lock ../base.tar ../baseline-store.rs src/*.rs src/store/batch.rs examples/del-lifecycle.rs
 getconf GNU_LIBC_VERSION
 cat /sys/fs/cgroup/cpu.max
 cat /sys/fs/cgroup/memory.max
} > ../evidence/build-environment.txt
export CARGO_TARGET_DIR=/tmp/del-lifecycle-target
export RUSTFLAGS='--cfg del_lifecycle_probe --check-cfg=cfg(del_lifecycle_probe)'
taskset -c 0,1 cargo build -j2 --offline --locked --release --example del-lifecycle
cp "$CARGO_TARGET_DIR/release/examples/del-lifecycle" ../probe
cd ..
sha256sum probe > evidence/elf.sha256

