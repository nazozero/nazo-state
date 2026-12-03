#!/bin/sh
set -eu
root=$(pwd)
bench=/tmp/nazo-codec-01
sed 's/Db::insert_bytes/Db::insert/g' "$bench/adapter.rs" > write-control.rs
for arm in base split; do
    for mode in sync write; do
        adapter="$bench/sync-original.rs"
        if [ "$mode" = write ]; then adapter="$root/write-control.rs"; fi
        python3 "$bench/build.py" "$root/$arm" "$adapter" "$root/$arm-$mode" --target-dir "$root/persist-target" --package nazo-state --features fixed-clock
    done
done
tar czf persist.tgz base-write base-sync split-write split-sync
