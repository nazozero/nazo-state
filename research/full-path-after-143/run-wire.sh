set -euo pipefail
for root in "$BASE" "$CAND"; do
  (cd "$root" && cargo +1.100.0 build --release --locked -p nazo-state-server)
done
read -r client server < <(python3 -c 'import os; a=sorted(os.sched_getaffinity(0)); print(a[0],a[-1])')
P=research/full-path-after-143
taskset -c "$client" python3 "$P/arrays.py" "$BASE/target/release/nazo-state-server" "$CAND/target/release/nazo-state-server" "$server" | tee "$DATA/arrays.csv"
python3 "$P/slow_arrays.py" "$BASE/target/release/nazo-state-server" "$CAND/target/release/nazo-state-server" 6 | tee "$DATA/slow-arrays.csv"
python3 "$P/tcp_controls.py" "$BASE/target/release/nazo-state-server" "$CAND/target/release/nazo-state-server" | tee "$DATA/tcp-controls.csv"
