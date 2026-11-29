#!/usr/bin/env python3
"""Recompute allocation deltas from the small source-bound census stdout."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
raw = HERE / "results/raw.jsonl"
rows = [json.loads(line) for line in raw.read_text().splitlines()]
assert rows[0] == {
    "kind": "metadata", "threads": 1, "repeats": 64,
    "vec_len": 4096, "string_len": 37, "timing": False,
}
data = {(r["backend"], r["operation"]): r for r in rows if r["kind"] == "allocation"}
assert len(data) == 22
summaries = []
for backend in ("baseline", "stack"):
    for operation in ("read", "update_keep", "tx_keep_0", "tx_keep_1", "tx_keep_2", "tx_keep_8"):
        r = data[backend, operation]
        n = int(operation.rsplit("_", 1)[1]) if operation.startswith("tx_keep") else 0
        expected = int(backend == "baseline" and n != 0)
        assert r["completed"] == 64
        assert r["alloc"] == r["dealloc"] == 64 * expected
        assert r["alloc_zeroed"] == r["realloc"] == 0
        assert r["alloc_requested_bytes"] == r["dealloc_requested_bytes"] == 64 * expected * n * 16
    for operation in ("tx_replace_pair", "tx_delete_pair"):
        r = data[backend, operation]
        expected_alloc = 3 if backend == "baseline" else 2
        expected_bytes = 320 if backend == "baseline" else 288
        assert r["completed"] == 64
        assert r["alloc"] == 64 * expected_alloc
        assert r["dealloc"] == 64 * (expected_alloc + 4)
        assert r["alloc_zeroed"] == r["realloc"] == 0
        assert r["alloc_requested_bytes"] == 64 * expected_bytes
        assert r["dealloc_requested_bytes"] == 64 * (expected_bytes + 2 * (4096 + 37))
    for operation in ("replace_pair_construct_outside_store", "delete_pair_construct_outside_store"):
        r = data[backend, operation]
        assert r["completed"] == 64
        assert r["alloc"] == 4 * 64
        assert r["alloc_requested_bytes"] == 64 * 2 * (4096 + 37)
        assert r["alloc_zeroed"] == r["realloc"] == r["dealloc"] == 0
    lifetime = [r for r in rows if r["kind"] == "lifetime" and r["backend"] == backend]
    assert lifetime == [{"kind": "lifetime", "backend": backend, "created": 264, "dropped": 264, "live": 0}]
    for (b, operation), r in data.items():
        if b == backend:
            summaries.append({
                "backend": b, "operation": operation, "completed": r["completed"],
                "per_completed_operation": {
                    k: v / r["completed"] for k, v in r.items()
                    if k not in ("kind", "backend", "operation", "completed")
                },
            })
assert rows[-1] == {"kind": "exact_drop", "objects": 528, "exactly_once": True}
receipt = {
    "scope": "allocation calls and requested sizes only; no timing, allocator-residency or RSS claim",
    "raw_sha256": hashlib.sha256(raw.read_bytes()).hexdigest(),
    "allocation_rows": len(data), "exact_drop_objects": 528,
    "all_checks_pass": True, "summary": summaries,
}
(HERE / "results/audit.json").write_text(json.dumps(receipt, indent=2) + "\n")
print(json.dumps({k: v for k, v in receipt.items() if k != "summary"}))
