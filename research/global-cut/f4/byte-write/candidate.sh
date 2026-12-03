#!/bin/sh
# Produce the exact measured library as a normal detached working tree.
set -eu
repo=$(cd "${1:?supply the nazo-state Git checkout}" && pwd)
dest=${2:?supply a new worktree path}
here=$(cd "$(dirname "$0")" && pwd)
git -C "$repo" worktree add --detach "$dest" a71b8e24aa00e77483b4b4c892ed1c61488ed436
git -C "$dest" apply "$here/selected.patch"
python3 - "$dest" "$here/ready-reserve.build.json" <<'PY'
import hashlib,json,sys
from pathlib import Path
root=Path(sys.argv[1])
expected=json.loads(Path(sys.argv[2]).read_text())['sources']
for name,sha in expected.items():
    assert hashlib.sha256((root/name).read_bytes()).hexdigest()==sha,name
print("verified",len(expected),"library inputs")
PY
(cd "$dest" && cargo build --locked --release --features fixed-clock)
