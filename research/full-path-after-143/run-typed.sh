set -euo pipefail
P=research/full-path-after-143
for root in "$BASE" "$CAND"; do
  cp "$P/typed.rs" "$root/examples/typed144.rs"
  (cd "$root" && cargo +1.100.0 build --release --locked --features persistence --example typed144)
done
python3 "$P/typed_windows.py" "$BASE/target/release/examples/typed144" "$CAND/target/release/examples/typed144" "$RUNNER_TEMP/typed-disk" "$DATA/typed.csv"
cat "$DATA/typed.csv"
