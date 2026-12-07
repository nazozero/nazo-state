#!/usr/bin/env bash
set -euo pipefail
repo=$(git rev-parse --show-toplevel)
base=$(realpath "$1")
device=$(mkdir -p "$2" && realpath "$2")
output=$(mkdir -p "$3" && realpath "$3")
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
driver=research/encoded-engine/continuation/evidence/adoption/embedded/driver
for arm in A B; do
    tree=$base
    if [[ "$arm" = B ]]; then tree=$repo; fi
    consumer="$scratch/consumer-$arm"
    cp -R "$base/$driver" "$consumer"
    if [[ "$arm" = B ]]; then
        (cd "$consumer" && patch -p1 < "$repo/research/type-aware-costs/consumer.patch")
    fi
    python3 - "$consumer/Cargo.toml" "$tree" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
text = p.read_text()
old = 'path="/home/agent/ns133-report"'
assert text.count(old) == 1
p.write_text(text.replace(old, 'path=' + json.dumps(sys.argv[2])))
PY
    cargo build --release --locked --manifest-path "$consumer/Cargo.toml" --target-dir "$scratch/target"
    cp "$scratch/target/release/embedded-adoption" "$scratch/$arm"
    git -C "$tree" rev-parse HEAD HEAD:src HEAD:crates > "$output/$arm.trees"
done
python3 "$repo/research/type-aware-costs/counters.py" "$scratch/A" "$scratch/B" "$device" "$output"
cat "$output/summary.csv"
