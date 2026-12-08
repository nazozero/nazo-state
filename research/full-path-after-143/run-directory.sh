set -euo pipefail
python3 research/full-path-after-143/lane_directory.py "$CAND" "$DATA"
for report in "$DATA"/*.csv; do echo "$report"; cat "$report"; done
