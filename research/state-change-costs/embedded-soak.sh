#!/usr/bin/env bash
# Run the independently replayed Memory/Write consumer from #135 for thirty minutes.
# Arguments are the candidate checkout, output directory, and a parent directory on the test volume.
set -euo pipefail
repo=$(cd "$1" && pwd)
mkdir -p "$2" "$3"
out=$(cd "$2" && pwd)
volume=$(cd "$3" && pwd)
harness=$(mktemp -d)
disk=$(mktemp -d "$volume/embedded-soak.XXXXXX")
trap 'rm -rf -- "$harness" "$disk"' EXIT
archive="$repo/research/encoded-path-costs/receipts/embedded-stability.tar.gz"
test "$(git hash-object "$archive")" = c69a3c643a89401de35c04f4ee28a11cd7cba8a4
tar -xzf "$archive" -C "$harness" evidence/reproduce.sh evidence/consumer evidence/verify.py evidence/verify_deadline.rs
cpu=$(python3 -c 'import os; print(min(os.sched_getaffinity(0)))')
git -C "$repo" rev-parse HEAD HEAD:src HEAD:crates > "$out/soak-source.txt"
git -C "$repo" diff --exit-code HEAD -- src crates Cargo.toml Cargo.lock
# reproduce.sh creates both directories, builds from git archive HEAD and checks its CSV and deadline.
set +e
bash "$harness/evidence/reproduce.sh" "$repo" "$harness/new" "$disk/data" "$cpu" 1800 > "$out/summary.txt" 2>&1
result=$?
set -e
for name in samples.csv process.log deadline.txt revision.txt consumer.sha256 toolchain.txt filesystem.txt launch-utc finish-utc; do
    if test -f "$harness/new/$name"; then cp "$harness/new/$name" "$out/"; fi
done
cat "$out/summary.txt"
exit "$result"
