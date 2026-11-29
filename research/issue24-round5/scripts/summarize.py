#!/usr/bin/env python3
"""Validate and summarize retained rows without running a measurement."""
import collections
import hashlib
import json
from pathlib import Path
import statistics


def main():
    work = Path(__file__).resolve().parents[1]
    path = work / "evidence/matrix.jsonl"
    meta = json.loads((work / "evidence/matrix.provenance.json").read_text())
    assert meta["status"] == "complete"
    assert meta["source_unchanged"] and meta["binary_unchanged"]
    assert hashlib.sha256(path.read_bytes()).hexdigest() == meta["rows_sha256"]
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    assert len(rows) == meta["completed_rows"] == meta["expected_rows"] == 236
    groups = collections.defaultdict(list)
    matches = collections.defaultdict(list)
    keys = ["mode", "variant", "rows", "columns", "replicas", "point_percent", "operations"]
    for sequence, row in enumerate(rows):
        assert row["sequence"] == sequence
        assert row["evidence_class"] == "exploratory_shared_host"
        assert not row["physical_exclusivity"]
        for missing in ["allocator_calls", "cpu_cycles", "instructions", "cache_misses", "branch_misses"]:
            assert row[missing] is None
        groups[tuple(row[k] for k in keys)].append(row)
        key = (row["variant"].split("-")[0], row["mode"], row["rows"], row["columns"],
               row["replicas"], row["point_percent"], row["operations"], row["seed"])
        matches[key].append((row["checksum"], row["final_checksum"]))
    for key, values in matches.items():
        assert len(set(values)) == 1, (key, values)
    summaries = []
    for key, values in sorted(groups.items()):
        expected = 5 if key[0] == "throughput" else 3
        assert len(values) == expected
        assert len({r["seed"] for r in values}) == expected
        result = dict(zip(keys, key))
        result["repetitions"] = len(values)
        result["capacity_bytes"] = sorted({r["vector_capacity_bytes"] + r["struct_bytes"] for r in values})
        for measure in ["setup_ns", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "ns_per_unit"]:
            samples = ([r["elapsed_ns"] / r["operations"] for r in values] if measure == "ns_per_unit"
                       else [r[measure] for r in values if r[measure] is not None])
            result[measure] = ({"min": min(samples), "median": statistics.median(samples), "max": max(samples),
                                "all": samples} if samples else None)
        summaries.append(result)
    result = {"rows": len(rows), "groups": len(groups), "matched_digest_groups": len(matches),
              "throughput_rows": sum(r["mode"] == "throughput" for r in rows),
              "latency_rows": sum(r["mode"] == "latency" for r in rows),
              "latency_samples_aggregated": sum(r["sample_count"] for r in rows),
              "quantiles": "nearest-rank per run; summaries are medians/ranges of run quantiles, not pooled quantiles",
              "summary": summaries}
    (work / "evidence/summary.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k: v for k, v in result.items() if k != "summary"}))


if __name__ == "__main__":
    main()

