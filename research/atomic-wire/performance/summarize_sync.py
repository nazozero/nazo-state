#!/usr/bin/env python3
"""Audit untimed durable-control count receipts and keep the concrete identities."""
import json
import subprocess
from pathlib import Path

from fixtures import BINARIES, ROOT
from probe_sync import CELLS
from run import sha

runs = ROOT / "out/sync-rounds.jsonl"
rows = [json.loads(line) for line in runs.read_text().splitlines()]
expected = {(a, c, r) for a in ("candidate", "redis", "valkey") for c in CELLS for r in range(1, 4)}
assert len(rows) == len(expected) == 36
assert {(r["arm"], r["cell"], r["rep"]) for r in rows} == expected
for r in rows:
    split = r["cell"].endswith("_split")
    assert r["verified_after_reopen"] == r["affected_keys"] == 32
    assert r["acks"] == (32 if split else 16)
    assert r["fdatasync_calls"] >= 0 and r["fsync_calls"] >= 0 and r["sync_errors"] == 0
    if r["arm"] != "candidate":
        assert r["effective"] == {"appendonly":"yes","appendfsync":"always","io-threads":"1","auto-aof-rewrite-percentage":"0"}
    r["total_sync_calls"] = r["fdatasync_calls"] + r["fsync_calls"]
p = ROOT / "out/sync-audit.json"
p.write_text(json.dumps({
    "candidates": {arm:{"elf_sha256":sha(path)} for arm, path in BINARIES.items() if arm != "baseline"},
    "counter_elf_sha256": sha(ROOT / "sync_count.so"),
    "counter_source_sha256": sha(ROOT / "sync_count.c"),
    "driver_source_sha256":sha(ROOT / "probe_sync.py"),
    "wire_oracle_source_sha256":sha(ROOT / "fixtures.py"),
    "server_launcher_sha256":sha(Path("/work/legacy/research/75-service/server_harness.py")),
    "storage_fstype":subprocess.check_output(["stat","-f","-c","%T",str(ROOT/"run-sync")],text=True).strip(),
    "rounds_sha256":sha(runs), "max_clients":128, "server_affinity":"4", "client_affinity":"9",
    "semantics":"ACK-to-ACK serial loopback writes. Fsync/fdatasync wrappers invoke the actual system calls. Reopen after stopping the process with SIGTERM. No durable timing comparison.",
    "rounds":rows,
}, indent=2)+"\n")



