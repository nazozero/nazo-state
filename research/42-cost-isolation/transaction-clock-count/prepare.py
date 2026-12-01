#!/usr/bin/env python3
"""Copy entire fixed Store modules; never instrument or edit engine source."""
import hashlib
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SPECS = {
    "baseline": (
        "af3f425c13d345e168eddb91dec60ee53baee237",
        "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053",
    ),
    "candidate": (
        "352140a095a9ea7e0bea85356b6a6bca3704480e",
        "08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e",
    ),
}
(HERE / "sources").mkdir(exist_ok=True)
manifest = {"schema": 1, "sources": {}, "kind": "actual call count, not performance"}
for label, (commit, expected) in SPECS.items():
    data = subprocess.check_output(["git", "-C", str(ROOT), "show", f"{commit}:src/store.rs"])
    actual = hashlib.sha256(data).hexdigest()
    if actual != expected:
        raise SystemExit(f"source mismatch: {label} {actual}")
    (HERE / "sources" / f"{label}.rs").write_bytes(data)
    manifest["sources"][label] = {"commit": commit, "path": "src/store.rs", "sha256": actual, "bytes": len(data)}
for filename in ["src/main.rs", "interpose.c"]:
    data = (HERE / filename).read_bytes()
    manifest[filename] = {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}
(HERE / "source-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
print(json.dumps({"prepared": True, "source_count": len(manifest["sources"])}))
