set -euo pipefail
python3 research/full-path-after-143/typed_arrival.py
cat "$DATA/typed-arrival.csv" "$DATA/typed-writers.csv"
