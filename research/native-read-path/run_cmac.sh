#!/usr/bin/env bash
set -euo pipefail
source_dir=${1:?prepared component source directory}
output=${2:?results directory}
binary="${CARGO_TARGET_DIR:-$source_dir/acceptance/target}/release/native-read"
mkdir -p "$output"
sha256sum "$binary" "$source_dir/acceptance/observer/native_read.rs" \
  "$source_dir/acceptance/observer/keyed_cmac.rs" "$source_dir/acceptance/Cargo.lock" \
  "$source_dir/src/store.rs" > "$output/environment.txt"
readelf -n "$binary" | awk '/Build ID/' >> "$output/environment.txt"
READ_WATCH=asm ACCEPTANCE_BLOCK=0 ACCEPTANCE_CPUS=0 taskset -c 0 "$binary" --keys 8192 >> "$output/environment.txt"
nm -nCS "$binary" | awk '/native_read_cmac|<aes::|<cmac::/' > "$output/elf-symbols.txt"
objdump -dC --disassemble=native_read_cmac "$binary" > "$output/native_read_cmac.asm"
cells=(
  '65536 65536 0,1,2,3 read'
  '65536 65536 0 read'
  '65536 64 0,1,2,3 read'
  '65536 65536 0,1,2,3 miss'
)
: > "$output/runs.jsonl"
for rep in 0 1 2 3 4 5; do
  for i in "${!cells[@]}"; do
    cell=${cells[$(((i+rep)%${#cells[@]}))]}
    read -r keys domain cpus workload <<< "$cell"
    READ_DOMAIN="$domain" ACCEPTANCE_BLOCK="$rep" ACCEPTANCE_CPUS="$cpus" taskset -c "$cpus" "$binary" --keys "$keys" --shards 256 --payload 64 --workload "$workload" >> "$output/runs.jsonl"
  done
done
