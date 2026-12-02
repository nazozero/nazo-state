#!/usr/bin/env bash
set -euo pipefail
source_dir=${1:?prepared source directory}
output=${2:?results directory}
binary="${CARGO_TARGET_DIR:-$source_dir/acceptance/target}/release/native-read"
mkdir -p "$output"
sha256sum "$binary" "$source_dir/acceptance/observer/native_read.rs" "$source_dir/acceptance/Cargo.lock" \
  "$source_dir/src/store.rs" > "$output/environment.txt"
readelf -n "$binary" | awk '/Build ID/' >> "$output/environment.txt"
: > "$output/runs.jsonl"
for rep in 0 1 2 3 4 5; do
  if ((rep % 2 == 0)); then
    engines=(nazo kevy)
  else
    engines=(kevy nazo)
  fi
  for engine in "${engines[@]}"; do
    READ_DOMAIN=64 ACCEPTANCE_BLOCK="$rep" ACCEPTANCE_CPUS=0,1,2,3 taskset -c 0,1,2,3 \
      "$binary" --keys 65536 --shards 256 --payload 64 --workload read --engine "$engine" >> "$output/runs.jsonl"
  done
done
