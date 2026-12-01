#!/usr/bin/env python3
"""Extract complete fixed source modules; never edit production source."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SPECS = {
    "baseline": ("af3f425c13d345e168eddb91dec60ee53baee237", "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053"),
    "reader": ("333cf679e4797ab92d63154ae1ae3319a92d9460", "2d34474e00e01d4b2e4c2605b93c84a98f8e28c0526ef0f05732362692969883"),
    "p2": ("42063b8143f822888fa230d9949b4b8ae0887d22", "968cbdc422d7a83fefe48849de7ceeb2fb60e1e9bb64f1ee08a45e766820c334"),
    "s4": ("45b515461e7272e7afa7be01894d1e2a0b1ee658", "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053"),
    "a2": ("7d7c39bd55708e81141c93fc29c9494973ffaa5e", "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053"),
}
parser = argparse.ArgumentParser()
for name in SPECS:
    parser.add_argument(f"--{name}-repo", type=Path, default=ROOT)
args = parser.parse_args()
manifest = {"schema": 2, "repository": "https://github.com/nazozero/nazo-state", "path": "src/store.rs", "sources": {}, "compiled_aliases": {"A": "baseline", "C": "baseline (second module definition)", "B": "p2", "D": "reader (ordinary Exclusive access)"}}
(HERE / "sources").mkdir(exist_ok=True)
for name, (commit, expected) in SPECS.items():
    repo = getattr(args, f"{name}_repo")
    data = subprocess.check_output(["git", "-C", str(repo), "show", f"{commit}:src/store.rs"])
    actual = hashlib.sha256(data).hexdigest()
    if actual != expected:
        raise SystemExit(f"source identity mismatch: {name}: {actual} != {expected}")
    manifest["sources"][name] = {"commit": commit, "sha256": actual, "bytes": len(data)}
    if name in ("baseline", "p2", "reader"):
        (HERE / "sources" / f"{name}.rs").write_bytes(data)
manifest["scope"] = "Only memory Store source equality. S4/A2 durable wrappers, worker threads and final ELF layouts are not represented by this equality."
(HERE / "source-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
print(json.dumps({"prepared": True, "sources": {k: v["sha256"] for k,v in manifest["sources"].items()}}))
