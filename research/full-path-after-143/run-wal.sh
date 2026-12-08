set -euo pipefail
python3 "$CAND/research/full-path-after-143/wal.py" "$BASE" "$CAND" "$DATA"
for report in "$DATA"/*.csv; do
  echo "$report"
  cat "$report"
done
