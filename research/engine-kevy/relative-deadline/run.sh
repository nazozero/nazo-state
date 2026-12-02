#!/usr/bin/env bash
set -euo pipefail
src=${1:?scratch source}
out=${2:?new results}
bin="${CARGO_TARGET_DIR:-$src/acceptance/target}/release/relative-deadline"
mkdir "$out"
cat > "$out/plan.txt" <<'EOF'
Rust 1.100.0, Edition 2024, production API baseline 726dd6b3
three arms: real public Store, exact absolute deadline mirror, relative deadline mirror
four workloads: 64K/256/64B all-no-TTL reads, all-TTL reads, first expiry, renewal (four workers)
each reader 2,097,152 ops, setters 65,536 ops total each phase, no per-operation timing
all live TTLs use seeded, varied, exact nanosecond deadlines; four workers pinned to 0,1,2,3
six processes per workload per arm, all six arm permutations, rotate cell order
independent single-caller allocations and exact far control with ±2^55 seconds
EOF
{
  rustc -vV
  uname -srm
  lscpu | awk '/^Model name:|^Thread\(s\)|^Hypervisor vendor:/'
  for id in 0 1 2 3; do cat "/sys/devices/system/cpu/cpu$id/topology/thread_siblings_list"; done
  for name in cpuset.cpus.effective cpu.max cpu.stat; do cat "/sys/fs/cgroup/$name"; done
  readelf -n "$bin" | awk '/Build ID/'
  sha256sum "$bin" "$src/acceptance/Cargo.lock" "$src/acceptance/observer/relative_deadline.rs" \
      "$src/acceptance/observer/packed.rs" "$src/src/store.rs"
} > "$out/identity.txt"

# Metrology and outlier controls must pass before collecting timing.
for arm in prod absolute packed; do
  for rep in 0 1 2; do
    DEADLINE_WORK=alloc DEADLINE_ARM="$arm" taskset -c 0 "$bin" --keys 65536 --shards 256 --payload 64 \
      >> "$out/geometry.jsonl"
  done
done
orders=(
  'prod absolute packed'
  'absolute packed prod'
  'packed prod absolute'
  'packed absolute prod'
  'absolute prod packed'
  'prod packed absolute'
)
modes=(none all first renew)
for rep in 0 1 2 3 4 5; do
  for idx in 0 1 2 3; do
    mode=${modes[$(((idx+rep)%4))]}
    read -r -a arms <<< "${orders[$rep]}"
    for arm in "${arms[@]}"; do
      DEADLINE_WORK="$mode" DEADLINE_ARM="$arm" DEADLINE_REP="$rep" taskset -c 0,1,2,3 \
        "$bin" --keys 65536 --shards 256 --payload 64 >> "$out/rounds.jsonl"
    done
  done
done
cat /sys/fs/cgroup/cpu.stat > "$out/cpu-after.txt"
