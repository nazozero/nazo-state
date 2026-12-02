#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
case "$(rustc --version)" in
  'rustc 1.100.0 (0ef1bc386 2026-11-09)') ;;
  *) echo "use the pinned rustc 1.100.0 (0ef1bc386 2026-11-09)" >&2; exit 1 ;;
esac
cpu_id=${CPU_ID:-5}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
out=${1:?"pass an output directory for receipts"}
mkdir -p "$out"
python3 make-input.py "$work/input"
sha256sum "$work/input"
cargo test --locked
cargo build --release --locked --target-dir "$work/ordinary"
for r in 0 1 2 3 4 5 6; do
  taskset -c "$cpu_id" "$work/ordinary/release/nazo-e-codec-lab" "$work/input" "$r" > "$out/timing-$r.tsv" 2> "$out/context-$r.txt"
done
# The captured run used /tmp on tmpfs. Re-check with df -T for another host.
taskset -c "$cpu_id" "$work/ordinary/release/nazo-e-codec-lab" write-files "$work/input" "$work/files" > "$out/tmpfs.tsv"
cargo build --release --locked --features alloc-count --target-dir "$work/instrumented"
taskset -c "$cpu_id" "$work/instrumented/release/nazo-e-codec-lab" "$work/input" 0 > "$out/alloc.tsv" 2> "$out/context-alloc.txt"
python3 summarize.py "$out"
wc -l "$out/summary.tsv" "$out/tmpfs.tsv"
