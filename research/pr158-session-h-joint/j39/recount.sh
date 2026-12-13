#!/bin/bash
set -euo pipefail
test "$(cat meter.rc)" = 1
test "$(wc -l <out/requests.jsonl)" = 1
head -4 out/meter.id|sha256sum --quiet -c -
python3 -B measure.py >out/counts.jsonl
test "$(wc -l <out/counts.jsonl)" = 28
sed -n '1~4p' out/counts.jsonl |head -1|cmp - out/requests.jsonl
echo 0 >counted
