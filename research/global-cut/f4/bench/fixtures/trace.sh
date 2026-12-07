#!/bin/sh
# Usage: sh fixtures/trace.sh /path/to/build/run /new/diag-dir
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
b=$(cd "$1" && pwd)
mkdir "$2"
out=$(cd "$2" && pwd)
cd "$out"
mkdir final
cargo build --release --locked --bin ack --manifest-path "$here/probe/Cargo.toml" --target-dir "$out/target"
for op in set tick fsync; do
    mkdir "probe-$op"
    strace -yy -f -s 35 -e trace=write,writev,pwrite64,fdatasync,fsync,msync -o "$op.strace" ./target/release/ack "$op" "$out/probe-$op"
    ./target/release/ack verify "$out/probe-$op"
done
for mode in full reuse; do
    mkdir "fixture-$mode"
    yes next | head -5 | strace -f -qq -yy -s 65 -e trace=write,fsync,fdatasync,link,linkat,rename,renameat,renameat2,unlink,unlinkat -o "final/diag-$mode.strace" "$b/portable" "$mode" "$out/fixture-$mode"
done
python3 "$here/trace_reduce.py"
