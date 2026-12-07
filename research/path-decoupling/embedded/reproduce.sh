#!/usr/bin/env bash
set -eu
if [ "$#" -ne 3 ]; then
  echo "usage: reproduce.sh CANDIDATE_TREE OUTPUT_DIR EXT4_WORK_DIR" >&2
  exit 2
fi
repo=$(realpath "$1")
output=$(mkdir -p "$2" && realpath "$2")
data=$(mkdir -p "$3" && realpath "$3")
if [ -e "$output/rounds.jsonl" ] || [ -e "$output/driver" ]; then
  echo "choose a fresh output directory so repeated measurements stay distinguishable" >&2
  exit 2
fi
original="$repo/research/encoded-engine/continuation/evidence/adoption/embedded"
cp -R "$original/driver" "$output/driver"
python3 - "$output/driver/Cargo.toml" "$repo" <<'PY'
from pathlib import Path
import json,sys
manifest=Path(sys.argv[1])
original=manifest.read_text()
assert original.count('path="/home/agent/ns133-report"') == 1
manifest.write_text(original.replace('path="/home/agent/ns133-report"', 'path='+json.dumps(sys.argv[2])))
PY
taskset -c 5,6 cargo build --release --locked --manifest-path "$output/driver/Cargo.toml" --target-dir "$output/target"
binary="$output/target/release/embedded-adoption"
python3 "$original/run.py" --binary "$binary" --root "$data" --out "$output/rounds.jsonl" --rounds 4
cp "$original/summarize.py" "$output/"
python3 "$output/summarize.py"
