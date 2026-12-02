#!/usr/bin/env bash
set -euo pipefail
source_dir=${1:?prepared acceptance source}
out=${2:?new output directory}
binary="${CARGO_TARGET_DIR:-$source_dir/acceptance/target}/release/native-read"
mkdir "$out"

# Freeze the two cells and six treatment orders before any timing.
cat > "$out/plan.txt" <<'EOF'
source 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
stock RandomState; cmac unmodified cmac 0.8.0; reuse cached CMAC subkeys, borrowed expanded key
six orders stock/cmac/reuse; cmac/reuse/stock; reuse/stock/cmac; reuse/cmac/stock; cmac/stock/reuse; stock/reuse/cmac
uniform hit: 65536 keys, 256 shards, 64B, CPUs 0,1,2,3
hot hit: 65536 keys with 64-key hotset, 256 shards, 64B, CPU 0
2097152 ops each worker per phase, none and 1:16 independent sampling; flip observer order in blocks 2,3
old/new CMAC store pair use the same OS-drawn key per process to match routing
EOF
{
  rustc -vV
  uname -srm
  readelf -n "$binary" | awk '/Build ID/'
  sha256sum "$binary" "$source_dir/src/store.rs" "$source_dir/acceptance/Cargo.lock" \
      "$source_dir/acceptance/observer/native_read.rs" \
      "$source_dir/acceptance/observer/reuse_key.rs" \
      "$source_dir/study-vendor/cmac-0.8.0/src/block_api.rs" \
      "$source_dir/study-vendor/cmac-0.8.0/src/lib.rs"
  cat /sys/fs/cgroup/cpuset.cpus.effective /sys/fs/cgroup/cpu.max /sys/fs/cgroup/cpu.stat
} > "$out/identity.txt"
READ_WATCH=asm ACCEPTANCE_BLOCK=0 ACCEPTANCE_CPUS=0 taskset -c 0 "$binary" --keys 8192 > "$out/verification.txt"
for fn in native_read_base native_read_cmac native_read_reused; do
  objdump -dC --disassemble="$fn" "$binary" | sed 's/[[:blank:]]\+$//' > "$out/$fn.asm"
done

for block in 0 1 2 3 4 5; do
  for cell in "$((block%2))" "$(((block+1)%2))"; do
    if ((cell==0)); then cpus=0,1,2,3; domain=65536; else cpus=0; domain=64; fi
    READ_DOMAIN="$domain" ACCEPTANCE_BLOCK="$block" ACCEPTANCE_CPUS="$cpus" taskset -c "$cpus" \
      "$binary" --keys 65536 --shards 256 --payload 64 --workload read >> "$out/rounds.jsonl"
  done
done
cat /sys/fs/cgroup/cpu.stat > "$out/cpu-after.txt"
