#!/usr/bin/env python3
"""Read-only re-accounting of the frozen author's receipts; no benchmarks."""
import collections
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(__file__).resolve().parent / "results"
FROZEN = "3c439011f05ada6fac7a11abcede1ac4f17c712d"
BASE = "5498d2ee9c779de99644a19342225681ce82d7e4"


def blob(ref, path):
    return subprocess.check_output(["git", "show", f"{ref}:{path}"], cwd=ROOT)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument("--archive", type=Path, required=True)
    args = p.parse_args()
    frozen = json.loads(blob(FROZEN, "docs/convergence/source-manifest.json"))
    mismatches = []
    for path, expected in frozen["files"].items():
        content = blob(FROZEN, path)
        if (digest(content), len(content)) != (expected["sha256"], expected["bytes"]):
            mismatches.append(path)
    assert not mismatches, mismatches
    production = [p for p in frozen["files"] if p.startswith(("src/", "crates/nazo-state-server/src/")) or p in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml")]
    changed = [p for p in production if blob(BASE, p) != blob(FROZEN, p)]
    receipt = {"frozen": FROZEN, "baseline": BASE, "manifest_files_checked": len(frozen["files"]), "production_changes": changed, "panels": {}, "pairs": [], "limits": []}
    source_identity = json.loads(blob(FROZEN, "research/write-contract/results/measured-source.json"))
    with tarfile.open(args.archive) as archive:
        for path, expected in source_identity["files"].items():
            content = archive.extractfile(path).read()
            assert digest(content) == expected["sha256"] and len(content) == expected["bytes"], path
        elfs = {}
        for source, folder in [("main", "nazo-main5498"), ("candidate", "nazo-write-contract"), ("a2", "nazo-a2069")]:
            elfs[source] = digest(archive.extractfile(folder + "/target/release/examples/reliability_probe").read())
        measured_production_differences = []
        for path in production:
            if not path.startswith("src/"):
                continue
            measured = archive.extractfile("nazo-write-contract/" + path).read()
            final = blob(FROZEN, path)
            if measured != final:
                measured_production_differences.append(path)
                # The changed helper belongs to the test module, excluded from release.
                assert measured.split(b"#[cfg(test)]")[0] == final.split(b"#[cfg(test)]")[0], path
    receipt["archive"] = {"sha256": digest(args.archive.read_bytes()), "bytes": args.archive.stat().st_size, "source_files_verified": len(source_identity["files"]), "measured_elf_sha256": elfs, "native_source_differences": measured_production_differences}
    groups = collections.defaultdict(list)
    total = 0
    for panel, expected in [("baseline", 112), ("write", 80), ("maintenance", 16), ("counts", 12), ("memory-isolation", 18)]:
        rows = [json.loads(s) for s in blob(FROZEN, f"research/write-contract/results/{panel}.jsonl").splitlines()]
        assert len(rows) == expected and all(r["exit"] == 0 for r in rows)
        seen = set()
        for r in rows:
            key = (r["source"], r["mode"], r["work"], r["callers"], r["bytes"], r["round"], r.get("observation", r["pass"]))
            assert key not in seen
            seen.add(key)
            assert r["ops"] > 0 and r["ops"] % r["callers"] == 0
            assert r["elapsed_ns"] > 0 and r["cpu_ns"] > 0
            assert r["samples"] == (r["ops"] if r["pass"] == "latency" else 0)
            if panel == "baseline":
                groups[(r["mode"], r["work"], r["callers"], r["bytes"], r["observation"])].append(r)
        receipt["panels"][panel] = {"processes": len(rows), "completed_operations": sum(r["ops"] for r in rows), "tail_sample_counts": sorted({r["samples"] for r in rows if r["pass"] == "latency"}), "p50_recorded": any("p50_ns" in r for r in rows)}
        if panel != "memory-isolation":
            identity = json.loads(blob(FROZEN, f"research/write-contract/results/{panel}.identity.json"))
            assert {s: v["sha256"] for s,v in identity["binaries"].items()} == elfs
        total += len(rows)
    fields = {"throughput": lambda r: r["ops"] * 1e9 / r["elapsed_ns"], "cpu_ns_per_op": lambda r: r["cpu_ns"] / r["ops"], "rss_kib": lambda r: r["rss_kib"], "pss_kib": lambda r: r["pss_kib"], "p95_ns": lambda r: r["p95_ns"], "p99_ns": lambda r: r["p99_ns"], "p999_ns": lambda r: r["p999_ns"]}
    for cell, rows in sorted(groups.items()):
        paired = {(r["source"], r["round"]): r for r in rows}
        for metric, fn in fields.items():
            if metric.startswith("p9") != (cell[-1] == "latency"):
                continue
            ratios = []
            for round_ in range(4):
                a, b = paired["main", round_], paired["candidate", round_]
                assert all(a[k] == b[k] for k in ["seed", "ops", "callers", "cycles", "maintenance", "samples"])
                ratios.append(fn(b) / fn(a))
            median = statistics.median(ratios)
            limit = 0.95 if metric == "throughput" else 1.10 if metric.startswith("p9") else 1.05
            breached = median < limit if metric == "throughput" else median > limit
            receipt["pairs"].append({"cell": cell, "metric": metric, "ratios": ratios, "median": median, "range": [min(ratios), max(ratios)], "review_threshold_breached": breached, "formal_process_count_gate": False, "tail_count_gate": cell[-1] != "latency" or min(r["samples"] for r in rows) >= 100000})
    assert total == 238
    receipt["total_processes"] = total
    receipt["limits"] = [
        "Four author repetitions per original cell are below the frozen five-process formal gate.",
        "Sync 12288 and Write 32768 latency observations per process are below the 100000 P99.9 count gate; mixed read/write roles are not separately recorded.",
        "No original process records P50 or raw latency samples; it cannot be reconstructed from P95/P99/P99.9.",
        "RSS/PSS are end-of-window snapshots, not peaks; performance includes final barrier and selected maintenance, but excludes setup, Drop and reopen CPU.",
        "Reopen wall includes verification and historical decode, not pure startup; post-run expected values are copied from the live store, not an independent concurrent history oracle.",
        "Eight maintenance cycles do not establish long-run space/RSS stability or a hard RPO.",
        "Same worker instructions do not establish equal whole-process runtime or exclude link-layout effects.",
        "#69 uses a different core and publishes before wait_written; only full historical engineering costs are comparable.",
        "No external competitor arm was measured in the author's 238 processes.",
        "This audit rechecks existing evidence; it is not another independent benchmark execution or independent author identity."
    ]
    OUT.mkdir(exist_ok=True)
    (OUT / "evidence-audit.json").write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps({"verified_processes": total, "manifest_files": len(frozen["files"]), "paired_review_breaches": sum(p["review_threshold_breached"] for p in receipt["pairs"]), "archive_sha256": receipt["archive"]["sha256"]}))


if __name__ == "__main__":
    main()
