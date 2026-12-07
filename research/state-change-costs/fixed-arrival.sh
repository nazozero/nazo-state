#!/usr/bin/env bash
# Reuse the frozen #135 scheduled-arrival client, runner and timestamp verifier.
set -euo pipefail
base=$1
candidate=$2
out=$(mkdir -p "$3" && realpath "$3")
repo=$(git rev-parse --show-toplevel)
mkdir -p "$out/inputs" "$out/bin" "$out/report"
archive="$repo/research/encoded-path-costs/receipts/fixed-load-summary.tar.gz"
tar -xzf "$archive" -C "$out/inputs" result/client.cc result/run.py result/analyze.py result/unpack.py
src="$out/inputs/result"
sha256sum "$archive" "$src"/{client.cc,run.py,analyze.py,unpack.py} > "$out/report/harness.sha256"
python3 -c 'import os; assert {0,1} <= os.sched_getaffinity(0), "the original 1+1 CPU assignment requires CPU 0 and 1"'
for arm in A B; do
    ref=$base
    if [[ "$arm" = B ]]; then ref=$candidate; fi
    ref=$(git -C "$repo" rev-parse "$ref^{commit}")
    tree="$out/build-$arm"
    mkdir "$tree"
    git -C "$repo" archive "$ref" Cargo.toml Cargo.lock src crates rust-toolchain.toml README.md | tar -x -C "$tree"
    git -C "$repo" ls-tree "$ref" src crates Cargo.toml Cargo.lock > "$out/report/$arm.trees"
    echo "$ref" > "$out/report/$arm.commit"
    (cd "$tree" && CARGO_INCREMENTAL=0 cargo build --release --locked -p nazo-state-server --target-dir "$tree/target")
    cp "$tree/target/release/nazo-state-server" "$out/bin/$arm.server"
done
if cmp -s "$out/bin/A.server" "$out/bin/B.server"; then echo "Identical A and B server binaries" >&2; exit 1; fi
sha256sum "$out/bin/"*.server > "$out/report/binaries.sha256"
rustc -Vv > "$out/report/rustc.txt"
g++ -std=c++20 -O2 -pthread "$src/client.cc" -o "$src/fixed-client"
py=python3
if ! "$py" -c 'import numpy' 2>/dev/null; then
    "$py" -m venv "$out/analysis-venv"
    py="$out/analysis-venv/bin/python"
    "$py" -m pip install --disable-pip-version-check 'numpy==2.2.6'
fi
"$py" -c 'import numpy; print(numpy.__version__)' > "$out/report/numpy.txt"
python3 "$src/run.py" "$repo" "$out/bin" "$out/raw" --rate 4000 --per-connection 8192
"$py" "$src/analyze.py" "$out/raw" "$out/report" --lossless
cp "$out/raw/"{identity.json,windows.jsonl,launch.log} "$out/report/"
"$py" "$src/unpack.py" "$out/raw/identity.json" "$out/report/lossless" "$out/decoded"
python3 - "$out/report" <<'PY'
import csv, json, pathlib, sys
folder = pathlib.Path(sys.argv[1])
rows = list(csv.DictReader((folder/'paired.csv').open()))
pooled = list(csv.DictReader((folder/'pooled.csv').open()))
metrics = ('schedule_to_last_byte','start_to_last_byte')
selected = [r for r in rows if r['metric'] in metrics]
assert len(selected)==4
print('FIXED ARRIVAL PAIRED', json.dumps(selected))
print('FIXED ARRIVAL POOLED', json.dumps([r for r in pooled if r['metric'] in metrics]))
PY
