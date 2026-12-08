set -euo pipefail
python3 research/full-path-after-143/typed_resources.py "$BASE" "$CAND" "$DATA"
for report in "$DATA"/*.csv; do cat "$report"; done
