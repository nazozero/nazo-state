#!/usr/bin/env python3
"""Recovery-only copy of the successful historical subset extraction.
Not a product run or a new full-matrix acceptance. Do not use to fabricate
author-static-proof.json or the never-generated final source receipt.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--repo", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
p = args.output
p.mkdir(parents=True, exist_ok=True)
sha = "e08ec3a4984c6d04eddd08bce13f3b87a95b2f20"
archive_path = "research/pr158-session-f/20261211/capabilities/negative-continuation/original-matrix-48775007041.zip"
b = subprocess.check_output(["git", "-C", str(args.repo), "show", sha + ":" + archive_path])
assert len(b) == 846754
assert hashlib.sha256(b).hexdigest() == "f078f1b6bdae55306eb1ad6a34cbf619228d6a4704294eca1027a6da30a631d8"
reviewed = {}
with zipfile.ZipFile(io.BytesIO(b)) as z:
    prefix = "f-capability-output/"
    def read(name):
        value = z.read(prefix + name)
        reviewed[name] = {"bytes": len(value), "sha256": hashlib.sha256(value).hexdigest()}
        return value
    results = json.loads(read("results.json"))
    cell = next(c for c in results["cases"] if c["id"] == "server-timeseries-only")
    steps = json.loads(read("steps.json"))
    raw = []
    for s in steps:
        if s["name"].startswith("server-timeseries-only") and any(str(w).startswith("--message-format") for w in s["command"]):
            text = read(s["stdout"])
            read(s["stderr"])
            arts = [json.loads(line) for line in text.splitlines() if line.strip()]
            selected = [x for x in arts if x.get("reason") == "compiler-artifact" and x.get("target", {}).get("name") in
                        ("omnilua", "nazo_state", "nazo_state_server", "nazo-state-server")]
            raw.append({"step": s, "artifacts": selected})
    for suffix in ["results.json", "checks.jsonl", "wire-observations.json", "topology.json"]:
        value = read("probes/server-timeseries-only/timeseries-explicit/" + suffix)
        path = p / ("historical-explicit-" + suffix.replace(".jsonl", ".ndjson"))
        assert not path.exists(), path
        path.write_bytes(value)
    review = {
        "schema": "timeseries-no-lua-evidence-gap/v1",
        "state": "source-and-retained-evidence-reviewed",
        "fixed_current_source": sha,
        "original_source": results["source"],
        "original_run": 48775007041,
        "original_job_failed": True,
        "archive": {"git_path": archive_path, "bytes": len(b), "sha256": hashlib.sha256(b).hexdigest()},
        "subset_reviewed": reviewed,
        "cell": cell,
        "raw_cargo_subset": raw,
        "full_archive_revalidated": False,
        "new_product_executed": False,
        "conclusion": "The original Explicit two-node probe really passed 14 observations, but normal Cargo output includes omnilua. The historical F-only service had no Lua selector; timeseries-only was not a no-Lua build. ELF bytes are not in this archive, so no fresh ELF hash verification is claimed.",
    }
    path = p / "historical-evidence-review.json"
    assert not path.exists(), path
    path.write_text(json.dumps(review, indent=2, sort_keys=True) + "\n")
