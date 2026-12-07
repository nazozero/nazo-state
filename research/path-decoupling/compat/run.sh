#!/bin/sh
set -eu
# Usage: run.sh REPOSITORY BASELINE_ELF CANDIDATE_ELF EXT4_SCRATCH OUTPUT_DIR
repo=$1
base=$2
candidate=$3
wal=$4
out=$5
mkdir -p "$wal" "$out"
export TMPDIR="$wal" PYTHONDONTWRITEBYTECODE=1
sha256sum "$base" "$candidate" > "$out/elf.sha256"
taskset -c 7,8 python "$repo/research/encoded-engine/tcp/cross_version.py" "$base" "$candidate" "$wal" "$out/cross-version.json"
for arm in baseline candidate; do
    case "$arm" in baseline) elf=$base ;; candidate) elf=$candidate ;; esac
    taskset -c 7,8 python "$repo/research/encoded-engine/tcp/transaction_reopen.py" "$elf" "$wal" "$out/$arm-transactions.json"
    taskset -c 7,8 python "$repo/crates/nazo-state-server/tests/linux/write_contract.py" "$elf" --output "$out/$arm-service.json"
done
self=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
taskset -c 7,8 python "$self/expiry_ack.py" "$repo" "$base" "$candidate" "$wal" "$out/ack-expiration.json"
