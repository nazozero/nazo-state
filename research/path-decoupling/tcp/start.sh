#!/usr/bin/env bash
set -eu
ctrl_dir=$(cd "$(dirname "$0")" && pwd)
: "${BASE_BIN:?}"
: "${NEW_BIN:?}"
: "${HARNESS:?}"
: "${OUTPUT:?}"
: "${KEVY_BIN:?}"
: "${KIVI_BIN:?}"
: "${REDIS_BIN:?}"
: "${VALKEY_BIN:?}"
: "${CLIENT_BIN:?}"
export SERVER_CPUS="${SERVER_CPUS:-0-2}" CLIENT_CPUS="${CLIENT_CPUS:-3,4}" PANEL_PORT="${PANEL_PORT:-21183}"
python3 "$ctrl_dir/panel.py" --harness "$HARNESS" --output "$OUTPUT" --baseline "$BASE_BIN" --candidate "$NEW_BIN" --rounds 6
python3 "$ctrl_dir/reduce.py" "$OUTPUT"
