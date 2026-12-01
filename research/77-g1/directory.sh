#!/bin/bash
set -eu
f=$(realpath "$1")
release=$(realpath "$2")
d=$(mktemp -d -p "$(realpath "$3")")
trap 'rm -rf "$d"' EXIT
lib="$d/probe.so"
cc -shared -fPIC -std=c11 -Wall -Wextra -Werror "$f/tools/acceptance/directory_sync_probe.c" -ldl -o "$lib"
binary=$(find "$release" -name 'directory_sync_retry-*' -type f -executable -print -quit)
sha256sum "$binary" "$lib"
env LD_PRELOAD="$lib" NAZO_DIRECTORY_RETRY_PATH="$d/created/nested" NAZO_DIRECTORY_FAIL_PARENT="$d" NAZO_DIRECTORY_SYNC_LOG="$d/events" "$binary" --ignored --exact retry_open_after_parent_sync_failure --nocapture --test-threads=1
cat "$d/events"
python3 - "$d/events" <<'PY'
from pathlib import Path
import sys
rows=Path(sys.argv[1]).read_text().splitlines()
assert rows[0]=="injected-eio" and "successful-resync" in rows[1:rows.index("ack")]
PY
