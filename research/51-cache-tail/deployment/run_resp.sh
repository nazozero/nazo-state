#!/bin/sh
# Run from this directory with absolute paths to the version-pinned server executables.
set -eu
: "${REDIS_BIN:?path to Redis 8.12.0 redis-server}"
: "${VALKEY_BIN:?path to Valkey 9.2.1 valkey-server}"
: "${CLIENT_CORE:=7}"
: "${SERVER_CORE:=8}"
run() { python3 resp_tail.py "$@" --client-cpu "$CLIENT_CORE" --server-cpu "$SERVER_CORE"; }
run "$REDIS_BIN" resp_results/redis-a --sequence sync,spread,noexpiry
run "$VALKEY_BIN" resp_results/valkey-a --sequence noexpiry,spread,sync
run "$VALKEY_BIN" resp_results/valkey-b --sequence sync,spread --seed 51052
run "$REDIS_BIN" resp_results/redis-b --sequence spread,sync --seed 51052
for rate in 8000 32000 2000 16000; do
 for server in redis valkey; do
  if test "$server" = redis; then bin="$REDIS_BIN"; else bin="$VALKEY_BIN"; fi
  run "$bin" "resp_curve/$server-$rate" --sequence noexpiry --group 8192 --seed 51051 --seconds 9 --rate "$rate"
 done
done
python3 summarize_resp.py
