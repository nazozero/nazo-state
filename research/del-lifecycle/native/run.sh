#!/bin/bash
set -euo pipefail
cd /tmp/del-lifecycle-21101
taskset -c 1 python3 run.py freeze /tmp/del-lifecycle-21101/round
taskset -c 1 python3 run.py run /tmp/del-lifecycle-21101/round
taskset -c 1 python3 run.py report /tmp/del-lifecycle-21101/round
for n in plan.json rounds.jsonl shards.jsonl; do
 gzip -cn "round/$n" > "evidence/$n.gz"
done
cp round/summary.json evidence/
(
 cd evidence
 sha256sum build-environment.txt elf.sha256 observation.patch plan.json.gz rounds.jsonl.gz shards.jsonl.gz summary.json > SHA256SUMS
)

