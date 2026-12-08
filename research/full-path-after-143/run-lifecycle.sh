set -euo pipefail
for tree in "$BASE" "$CAND"; do (cd "$tree" && cargo +1.100.0 build --release --locked -p nazo-state-server); done
peer="$RUNNER_TEMP/valkey"
git clone --quiet --depth 1 --branch 9.2.1 https://github.com/valkey-io/valkey.git "$peer"
test "$(git -C "$peer" rev-parse HEAD)" = d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef
make -s -C "$peer" -j2 valkey-server > "$RUNNER_TEMP/valkey-build.log" 2>&1
"$peer/src/valkey-server" --version
read -r client server < <(python3 -c 'import os; a=sorted(os.sched_getaffinity(0));print(a[0],a[-1])')
old="$BASE/target/release/nazo-state-server"
new="$CAND/target/release/nazo-state-server"
taskset -c "$client" python3 research/full-path-after-140/tcp_lifecycle.py "$old" "$new" "$peer/src/valkey-server" "$server" | tee "$DATA/lifecycle.csv"
taskset -c "$client" python3 research/full-path-after-141/refill.py "$new" "$peer/src/valkey-server" "$server" | tee "$DATA/refill.csv"
