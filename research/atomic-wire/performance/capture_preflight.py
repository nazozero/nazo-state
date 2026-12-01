#!/usr/bin/env python3
"""Persist compact pilot status and hashes of underlying test receipts."""
import json
from pathlib import Path

from run import OUT, sha

records = []
for arm in ("redis", "valkey", "nazo-wire"):
    src = OUT / f"pilot-{arm}.json"
    r = json.loads(src.read_text())
    config = r["config"]
    measured = r["result"]["measurement"]
    oracle = r["result"]["oracle"]
    warmup = r["result"]["warmup"]
    assert measured["errors"] == warmup["errors"] == 0 and oracle["passed"]
    assert measured["operations"] == 512 and warmup["operations"] == 128
    records.append({
        "arm": arm, "config": config, "measured_operations": measured["operations"],
        "warmup_operations": warmup["operations"], "oracle": oracle,
        "pilot_raw_sha256": sha(src),
    })
with (OUT/"client-pilot.json").open("w") as out:
    json.dump({"runs":records}, out, indent=2)
    out.write("\n")

