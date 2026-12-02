#!/usr/bin/env bash
# Run from a clean, frozen tracked Git checkout with the study files supplied separately.
set -euo pipefail
source_dir=${1:?prepared source directory}
output=${2:?results directory}
binary="${CARGO_TARGET_DIR:-$source_dir/acceptance/target}/release/native-read"
mkdir -p "$output"
{
  rustc -vV
  cargo -V
  uname -srm
  ldd --version | awk 'NR == 1'
  lscpu | awk '/^Architecture:|^CPU\(s\):|^Model name:|^Thread\(s\) per core:|^Hypervisor vendor:/'
  for cpu in 0 1 2 3; do
    printf 'CPU %s siblings ' "$cpu"
    cat "/sys/devices/system/cpu/cpu$cpu/topology/thread_siblings_list"
  done
  for item in cpuset.cpus.effective cpu.max cpu.stat; do
    cat "/sys/fs/cgroup/$item"
  done
  cat /proc/sys/kernel/perf_event_paranoid
  sha256sum "$binary" "$source_dir/acceptance/Cargo.lock" "$source_dir/acceptance/observer/native_read.rs" "$source_dir/src/store.rs"
  readelf -n "$binary" | awk '/Build ID/'
  sha256sum "${CARGO_HOME:-$HOME/.cargo}/registry/cache/"*/kevy-embedded-7.0.0.crate
} > "$output/environment.txt"
READ_WATCH=asm ACCEPTANCE_BLOCK=0 ACCEPTANCE_CPUS=0 taskset -c 0 "$binary" --keys 8192 >/dev/null
for fn in native_read_base native_read_filter native_read_kevy; do
  objdump -dC --disassemble="$fn" "$binary" > "$output/$fn.asm"
done
nm -nCS "$binary" | awk '/native_read|std::hash::random::RandomState|clock_gettime|sys::sync::rwlock/' > "$output/elf-symbols.txt"

# Six blocks use all six treatment permutations. Global cells rotate too.
cells=(
  '65536 65536 0,1,2,3 read'
  '65536 65536 0 read'
  '8192 8192 0,1,2,3 read'
  '8192 8192 0 read'
  '524288 524288 0,1,2,3 read'
  '524288 524288 0 read'
  '65536 64 0,1,2,3 read'
  '65536 65536 0,1,2,3 miss'
)
: > "$output/runs.jsonl"
: > "$output/predicates.jsonl"
for rep in 0 1 2 3 4 5; do
  for i in "${!cells[@]}"; do
    cell=${cells[$(((i+rep)%${#cells[@]}))]}
    read -r keys domain cpus workload <<< "$cell"
    export READ_DOMAIN="$domain" ACCEPTANCE_BLOCK="$rep" ACCEPTANCE_CPUS="$cpus"
    taskset -c "$cpus" "$binary" --keys "$keys" --shards 256 --payload 64 --workload "$workload" >> "$output/runs.jsonl"
    if [[ "$cpus" == '0,1,2,3' ]]; then
      READ_WATCH=probe taskset -c 0 "$binary" --keys "$keys" --shards 256 --payload 64 --workload "$workload" >> "$output/predicates.jsonl"
    fi
  done
done
cat /sys/fs/cgroup/cpu.stat > "$output/cpu-end.txt"
