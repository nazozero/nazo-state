#!/bin/sh
set -eu
# Arguments: repo baseline-server candidate-server output ext4-work-dir server-cpus client-cpus
test "$#" = 7
repo=$(realpath "$1")
base=$(realpath "$2")
candidate=$(realpath "$3")
out=$(mkdir -p "$4" && realpath "$4")
export TMPDIR=$(mkdir -p "$5" && realpath "$5")
driver=$(dirname "$(realpath "$0")")
python3 "$driver/tcp.py" "$base" "$candidate" "$out/wire" --servers "$6" --client "$7"
python3 "$driver/report.py" "$out/wire/raw.jsonl" >"$out/wire/paired.txt"
for variant in base candidate; do
 if [ "$variant" = base ]; then bin=$base; else bin=$candidate; fi
 taskset -c "$6,$7" python3 "$driver/contract.py" "$repo" "$bin" "$out/$variant-contract.json"
 taskset -c "$6,$7" python3 "$driver/fault.py" "$repo" "$bin" "$out/$variant-fault.json"
 taskset -c "$6,$7" python3 "$driver/check-digits.py" "$repo" "$bin" "$out/$variant-digits.json"
done
cc -O2 -shared -fPIC "$repo/research/path-decoupling/getex/count_alloc.c" -o "$out/alloc.so"
taskset -c "$6,$7" python3 "$driver/alloc.py" "$repo" "$base" "$candidate" "$out/allocations.csv" "$TMPDIR"
