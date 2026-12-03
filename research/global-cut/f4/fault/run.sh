#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
out=${1:-$(mktemp -d)}
mkdir -p "$out"
out=$(cd "$out" && pwd)
export CARGO_TARGET_DIR="$out/target"
cargo build --locked --example checkpoint_fault_driver --example f4_parallel_fault
bin="$CARGO_TARGET_DIR/debug/examples"
cc -Wall -Wextra -Werror -shared -fPIC f4/fault/archive_io.c -ldl -o "$out/archive_io.so"
cc -Wall -Wextra -Werror -shared -fPIC fault/rename_stop.c -ldl -o "$out/rename_stop.so"
for mode in full reuse; do
    export NAZO_F4="$mode"
    python3 f4/fault/check_f4.py "$bin/checkpoint_fault_driver" "$mode" "$out/archive_io.so" "$out/rename_stop.so" "$bin/f4_parallel_fault" > "$out/$mode.jsonl"
    prefix="$out/$mode-inherited.jsonl"
    python3 fault/check.py "$bin/checkpoint_fault_driver" "$out/rename_stop.so" > "$prefix"
    python3 fault/check_rotation.py "$bin/checkpoint_fault_driver" "$out/rename_stop.so" >> "$prefix"
    python3 fault/check_edges.py --fixed "$bin/checkpoint_fault_driver" "$out/rename_stop.so" >> "$prefix"
    python3 fault/check_swap.py --fixed "$bin/checkpoint_fault_driver" >> "$prefix"
done
wc -l "$out"/*.jsonl