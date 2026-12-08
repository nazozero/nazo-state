set -euo pipefail
P=research/full-path-after-143
only="$RUNNER_TEMP/typed-only"
git -C "$CAND" worktree add --detach "$only" 94b31c84919ab02e6f5abbb35202351b92cbe9db
cp "$CAND/src/codec.rs" "$only/src/codec.rs"
for root in "$BASE" "$CAND" "$only"; do
  cp "$CAND/$P/typed.rs" "$root/examples/typed144.rs"
  (cd "$root" && cargo +1.100.0 build --release --locked --features persistence --example typed144)
done
app=target/release/examples/typed144
python3 "$P/typed_windows.py" "$BASE/$app" "$CAND/$app" "$RUNNER_TEMP/typed-disk" "$DATA/typed.csv"
TYPED_ATTRIBUTION=1 python3 "$P/typed_windows.py" "$BASE/$app" "$only/$app" "$RUNNER_TEMP/typed-disk" "$DATA/typed-only.csv"
TYPED_ATTRIBUTION=1 python3 "$P/typed_windows.py" "$only/$app" "$CAND/$app" "$RUNNER_TEMP/typed-disk" "$DATA/typed-wal-interaction.csv"
cat "$DATA"/typed*.csv
