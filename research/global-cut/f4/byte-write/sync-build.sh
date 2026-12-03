#!/bin/sh
set -eu
work=$(cd "$1" && pwd)
source=$(cd "$2" && pwd)
cd "$work"
mkdir -p sync-original
tar xf base.tar -C sync-original
sed -e 's/WriteStore/DurableStore/g' -e 's/self.0.written_prefix().unwrap().sync()/self.0.durability_barrier()/' adapter.rs > sync.rs
sed 's/Db::insert_bytes/Db::insert/' sync.rs > sync-original.rs
python3 build.py sync-original sync-original.rs sync-original-elf --target-dir target-sync-original --package nazo-state --features fixed-clock
python3 build.py base sync.rs sync-ready --target-dir target --package nazo-state --features fixed-clock
sed 's/AppendFsync::No/AppendFsync::Always/' "$source/kevy_common.rs" > kevy-sync-common.rs
sed 's/kevy_common.rs/kevy-sync-common.rs/' "$source/aof_fence.rs" > sync-kevy.rs
python3 build.py "$source/kevy" sync-kevy.rs sync-kevy --target-dir target-kevy --package paired-kevy --features ''
