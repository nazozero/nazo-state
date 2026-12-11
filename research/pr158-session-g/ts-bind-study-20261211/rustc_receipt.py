#!/usr/bin/env python3
"""Record the actual workspace rustc argv, then replace this process unchanged."""
import hashlib
import json
import os
from pathlib import Path
import sys
import time

args = sys.argv[1:]
root = Path(os.environ["G_RUSTC_RECEIPTS"])
root.mkdir(parents=True, exist_ok=True)
value = {
    "schema": "session-g.actual-rustc-argv.v1",
    "cwd": os.getcwd(),
    "argv": args,
    "pid": os.getpid(),
    "environment": {k: v for k, v in os.environ.items()
                    if k.startswith(("CARGO_PROFILE_", "CARGO_BUILD_"))
                    or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_TARGET_DIR")},
}
data = (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()
name = f"{time.time_ns()}-{os.getpid()}-{hashlib.sha256(data).hexdigest()}.json"
with (root / name).open("xb") as out:
    out.write(data)
os.execv(args[0], args)
