#!/bin/sh
set -eu
p=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
cd "$p"
if [ ! -d reserve-base ]; then
    mkdir reserve-base
    tar xf base.tar -C reserve-base
    for patch in byte-put bounded-batch producer-frame byte-reserve; do
        (cd reserve-base && git apply "$here/$patch.patch")
    done
fi
python3 build.py reserve-base sync.rs fixed-sync --target-dir target-reserve --package nazo-state --features fixed-clock
sed 's/self.0.written_prefix().unwrap().sync()/self.0.checkpoint()/' adapter.rs > maintain.rs
sed 's/Db::insert_bytes/Db::insert/' maintain.rs > maintain-base.rs
python3 build.py sync-original maintain-base.rs base-maintain --target-dir target-sync-original --package nazo-state --features fixed-clock
python3 build.py reserve-base maintain.rs fixed-maintain --target-dir target-reserve --package nazo-state --features fixed-clock
