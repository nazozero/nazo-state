#!/usr/bin/env python3
"""Extract entire committed modules, leaving all production bytes unchanged."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BASE = "af3f425c13d345e168eddb91dec60ee53baee237"
CANDIDATE = "feccef1ebca029e18aee2b2c4c70ad1b46bfc88f"


def source(repo, revision, name):
    return subprocess.check_output(["git", "-C", str(repo), "show", f"{revision}:src/{name}.rs"])


def receipt(data):
    return {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}


parser = argparse.ArgumentParser()
parser.add_argument("--baseline-repo", type=Path, default=ROOT)
parser.add_argument("--candidate-repo", type=Path, default=ROOT)
args = parser.parse_args()
(HERE / "sources").mkdir(exist_ok=True)
manifest = {
    "schema": 1,
    "baseline_commit": BASE,
    "candidate_commit": CANDIDATE,
    "sources": {},
    "wrappers": {},
    "compiled_aliases": {"A": "baseline", "C": "baseline second module", "B": "candidate"},
    "scope": "Encoding component only: actual private encoders and Postcard serialization; no Store locks, native mutation, WAL, sync or ACK.",
}
for name in ["store", "commit", "journal"]:
    data = source(args.baseline_repo, BASE, name)
    if data != source(args.candidate_repo, CANDIDATE, name):
        raise SystemExit(f"unexpected common-module change: {name}")
    (HERE / "sources" / f"{name}.rs").write_bytes(data)
    manifest["sources"][name] = receipt(data) | {"commit": BASE}
for name, repo, revision in [
    ("baseline", args.baseline_repo, BASE),
    ("candidate", args.candidate_repo, CANDIDATE),
]:
    data = source(repo, revision, "durable")
    (HERE / "sources" / f"{name}.rs").write_bytes(data)
    manifest["sources"][name] = receipt(data) | {"commit": revision, "path": "src/durable.rs"}
for name in ["baseline.rs", "candidate.rs", "decode.rs"]:
    manifest["wrappers"][name] = receipt((HERE / "wrappers" / name).read_bytes())
manifest["main"] = receipt((HERE / "src" / "main.rs").read_bytes())
(HERE / "source-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
print(json.dumps({"prepared": True, "sources": manifest["sources"], "wrappers": manifest["wrappers"]}))
