#!/usr/bin/env python3
"""Validate and summarize the frozen 108-trial engine reference screen.

This reads existing aggregates only. It does not run engines, build code, alter
the raw CSV, or modify the frozen runner. Recompute from research/data-layout:

    python3 analysis/engine_summary.py

Add --verify-local-binaries to require that the original executable paths still
exist and match their manifest hashes. Reanalysis otherwise needs only the
checked-out frozen sources, raw CSV and manifest.
"""

import argparse
from collections import defaultdict
import csv
import hashlib
import io
import json
import math
from pathlib import Path
import random
import re
from statistics import median
import subprocess


ROOT = Path(__file__).resolve().parents[1]
REPOSITORY = ROOT.parent.parent
BASELINE = "306d40af3cbf2fa591ddc7735064078ce2000903"
RUSTC = "rustc 1.100.0 (0ef1bc386 2026-11-09)"
ENGINES = ["nazo", "kevy", "valkey"]
WORKLOADS = ["read", "ttl_read", "write", "incr", "nx", "txn"]
NAMES = {"nazo": "Nazo baseline", "kevy": "Kevy Embedded", "valkey": "Valkey"}
LABELS = {
    "read": "Byte hit",
    "ttl_read": "Live-TTL byte hit",
    "write": "Existing byte overwrite",
    "incr": "Atomic integer increment",
    "nx": "NX claim / winner release",
    "txn": "Isolated two-key +1 / −1",
}
FIELDS = [
    "order", "repeat", "engine", "workload", "threads", "shards", "keys", "payload", "seconds",
    "attempted", "successful", "errors", "ops_per_second", "latency_kind", "samples", "p50_ns", "p95_ns", "p99_ns",
    "p999_ns", "max_sampled_ns", "total_cpu_cores", "sampled_total_peak_rss_kib", "sampled_total_peak_pss_kib",
    "claimed", "rejected", "checksum", "integer_sum_before", "integer_sum_after", "invariant_ok", "rustc",
    "kevy_version", "valkey_version",
]
PRODUCTION_PATHS = [
    "src", "Cargo.toml", "Cargo.lock", "benchmarks/src", "benchmarks/Cargo.toml",
    "benchmarks/Cargo.lock", "benchmarks/build.rs",
]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def natural(row, field):
    value = int(row[field])
    require(value >= 0, f"trial {row['order']}: negative {field}")
    return value


def real(row, field):
    value = float(row[field])
    require(math.isfinite(value), f"trial {row['order']}: nonfinite {field}")
    return value


def validate(raw_path, manifest_path, verify_local_binaries):
    raw_bytes = raw_path.read_bytes()
    manifest = json.loads(manifest_path.read_text())
    require(raw_bytes.endswith(b"\n"), "raw CSV has an unfinished final line")
    require(manifest["fixed_baseline"] == BASELINE, "unexpected fixed baseline")
    require(manifest["compiler"].splitlines()[0] == RUSTC, "manifest compiler differs from frozen Rust 1.100.0")
    require("release: 1.100.0" in manifest["compiler"].splitlines(), "missing compiler release provenance")
    parameters = manifest["parameters"]
    require(parameters["repetitions"] == 3 and parameters["threads"] == [1, 4], "unexpected repetition/thread matrix")
    require(parameters["workloads"] == WORKLOADS, "unexpected workload matrix")
    require(parameters["seconds"] == 1.0 and parameters["warmup"] == 0.25, "unexpected timing configuration")
    require(parameters["cpus"] == "0-7", "unexpected shared CPU affinity")
    require("memory-only" in manifest["scope"] and "no candidate integration" in manifest["scope"], "unexpected comparison scope")
    for field in ["binary_sha256", "server_sha256"]:
        require(re.fullmatch(r"[0-9a-f]{64}", manifest[field]) is not None, f"invalid {field}")

    expected_sources = {
        str(path.relative_to(REPOSITORY))
        for directory in [REPOSITORY / "src", REPOSITORY / "benchmarks/src"]
        for path in directory.rglob("*.rs")
    }
    expected_sources.update(path for path in PRODUCTION_PATHS if (REPOSITORY / path).is_file())
    expected_sources.add("research/data-layout/scripts/engine_controls.py")
    require(set(manifest["source_sha256"]) == expected_sources, "source manifest coverage differs from the frozen harness")
    for relative, expected_hash in manifest["source_sha256"].items():
        require(sha(REPOSITORY / relative) == expected_hash, f"source fingerprint differs: {relative}")
    subprocess.run(
        ["git", "diff", "--exit-code", BASELINE, "--", *PRODUCTION_PATHS],
        cwd=REPOSITORY, check=True, capture_output=True,
    )
    if verify_local_binaries:
        for parameter, field in [("binary", "binary_sha256"), ("valkey_server", "server_sha256")]:
            path = Path(parameters[parameter])
            require(path.is_file() and sha(path) == manifest[field], f"original local executable missing or changed: {parameter}")

    jobs = [[repeat, workload, threads, engine]
            for repeat in range(3) for workload in WORKLOADS for threads in [1, 4] for engine in ENGINES]
    random.Random(20261129).shuffle(jobs)
    require(manifest["jobs"] == jobs, "manifest jobs differ from the frozen randomized matrix")
    reader = csv.DictReader(io.StringIO(raw_bytes.decode()))
    require(reader.fieldnames == FIELDS, "CSV schema differs from the frozen output")
    rows = list(reader)
    require(len(rows) == len(jobs) == 108, f"expected 108 trials, found {len(rows)}")
    groups = defaultdict(list)
    for order, (row, job) in enumerate(zip(rows, jobs, strict=True)):
        require(set(row) == set(FIELDS) and all(value is not None for value in row.values()), f"incomplete trial {order}")
        repeat, workload, threads, engine = job
        expected = {"order": order, "repeat": repeat, "engine": engine, "workload": workload,
                    "threads": threads, "shards": 256, "keys": 65536, "payload": 64}
        for field, value in expected.items():
            require(row[field] == str(value), f"trial {order}: job identity mismatch in {field}")
        require(row["rustc"] == RUSTC and row["kevy_version"] == "7.0.0", f"trial {order}: compiler/Kevy version mismatch")
        if engine == "valkey":
            require(row["valkey_version"].startswith("Valkey server v=9.2.1 "), f"trial {order}: Valkey version mismatch")
        else:
            require(row["valkey_version"] == "", f"trial {order}: unexpected Valkey version on embedded row")
        require(row["latency_kind"] == "closed_loop_service_time", f"trial {order}: incompatible latency definition")
        require(row["invariant_ok"] == "True", f"trial {order}: harness invariant failed")
        attempted, successful, errors = [natural(row, field) for field in ["attempted", "successful", "errors"]]
        require(attempted == successful and successful > 0 and errors == 0, f"trial {order}: operation accounting failed")
        seconds = real(row, "seconds")
        rate = real(row, "ops_per_second")
        require(seconds >= parameters["seconds"], f"trial {order}: elapsed interval shorter than nominal interval")
        require(math.isclose(rate, successful / seconds, rel_tol=1e-12, abs_tol=1e-8), f"trial {order}: throughput arithmetic mismatch")
        samples = natural(row, "samples")
        require(0 < samples <= successful, f"trial {order}: invalid sample count")
        quantiles = [natural(row, field) for field in ["p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_sampled_ns"]]
        require(quantiles == sorted(quantiles), f"trial {order}: nonmonotone sampled quantiles")
        require(real(row, "total_cpu_cores") >= 0, f"trial {order}: negative CPU")
        rss, pss = [natural(row, field) for field in ["sampled_total_peak_rss_kib", "sampled_total_peak_pss_kib"]]
        require(0 < pss <= rss, f"trial {order}: invalid sampled RSS/PSS")
        claimed, rejected, checksum = [natural(row, field) for field in ["claimed", "rejected", "checksum"]]
        require(checksum < 2**64, f"trial {order}: checksum exceeds u64")
        # Every successful byte hit consumes len + first byte + last byte.
        # The frozen payload is 64 repetitions of ASCII 'x': 64 + 120 + 120.
        byte_checksum = 304
        if workload in {"read", "ttl_read"}:
            require(checksum == (successful * byte_checksum) % 2**64, f"trial {order}: byte-read checksum mismatch")
        elif workload == "write":
            require(checksum == 0, f"trial {order}: unexpected overwrite checksum")
        if workload == "nx":
            require(claimed + rejected == successful, f"trial {order}: NX decisions do not sum to successful operations")
            require(checksum == (claimed * byte_checksum) % 2**64, f"trial {order}: NX release checksum mismatch")
            if threads == 1:
                require(rejected == 0, f"trial {order}: uncontended nonexpiring NX unexpectedly rejected")
        else:
            require(claimed == rejected == 0, f"trial {order}: unexpected NX counters")
        if workload in {"incr", "txn"}:
            before, after = int(row["integer_sum_before"]), int(row["integer_sum_after"])
            change = successful if workload == "incr" else 0
            require(after - before == change, f"trial {order}: integer aggregate invariant mismatch")
        else:
            require(row["integer_sum_before"] == row["integer_sum_after"] == "", f"trial {order}: unexpected integer invariant fields")
        groups[(workload, threads, engine)].append(row)
    require(len(groups) == 36, "expected 36 workload/thread/engine cells")
    for key, trials in groups.items():
        require(sorted(int(row["repeat"]) for row in trials) == [0, 1, 2], f"unequal repetition coverage: {key}")
    require(len({row["valkey_version"] for row in rows if row["engine"] == "valkey"}) == 1, "mixed Valkey builds")
    return rows, groups, manifest, hashlib.sha256(raw_bytes).hexdigest()


def summarize(groups):
    summaries = []
    for workload in WORKLOADS:
        for threads in [1, 4]:
            for engine in ENGINES:
                rows = groups[(workload, threads, engine)]
                summary = {"workload": workload, "threads": threads, "engine": engine, "trials": len(rows)}
                for field, label in [
                    ("ops_per_second", "ops_per_second"),
                    ("p99_ns", "sampled_p99_ns"),
                    ("total_cpu_cores", "total_cpu_cores"),
                    ("sampled_total_peak_rss_kib", "sampled_total_peak_rss_kib"),
                    ("sampled_total_peak_pss_kib", "sampled_total_peak_pss_kib"),
                ]:
                    values = [float(row[field]) if field in {"ops_per_second", "total_cpu_cores"} else int(row[field]) for row in rows]
                    summary[f"median_{label}"] = median(values)
                    summary[f"min_{label}"] = min(values)
                    summary[f"max_{label}"] = max(values)
                summary["min_latency_samples"] = min(int(row["samples"]) for row in rows)
                summary["max_latency_samples"] = max(int(row["samples"]) for row in rows)
                summary["median_claimed_per_second"] = median(int(row["claimed"]) / float(row["seconds"]) for row in rows)
                summary["median_rejected_per_second"] = median(int(row["rejected"]) / float(row["seconds"]) for row in rows)
                summary["max_rejected_fraction"] = max(int(row["rejected"]) / int(row["successful"]) for row in rows)
                summaries.append(summary)
    return summaries


def report(rows, summaries, manifest, raw_hash, manifest_hash):
    cells = {(row["workload"], row["threads"], row["engine"]): row for row in summaries}
    lines = [
        "# Full-engine reference screen", "",
        "**All 108 trials completed with zero operation errors and all recorded invariants passed.** "
        "These results measure the unchanged Nazo baseline, Kevy Embedded 7.0.0 and Valkey 9.2.1. "
        "None of the page or rank candidates is integrated into these engines; this screen establishes "
        "reference behavior and does not measure a candidate's engine-level improvement.", "",
        "The recorded baseline is "
        f"[`{BASELINE}`](https://github.com/nazozero/nazo-state/tree/{BASELINE}). "
        "All three engines use the existing repository harness and its memory-only workload contracts.", "",
        "## Configuration and calculation", "",
        "- Rust **1.100.0**, compiler commit `0ef1bc386059596dada8fb65b50425aab2ea637a`.",
        "- Three repetitions of six workloads, at one and four client threads, for each engine: **36 cells, 108 trials**.",
        "- Each trial warms up for **0.25 seconds** and measures for **1 second**, including any final in-flight completion in the recorded elapsed interval.",
        "- **65,536 possible 16-byte keys**; byte scenarios use 64-byte payloads. Integer scenarios use Nazo native `i64` and reference numeric-string operations; their CSV `payload=64` is a configuration field, not the integer value size.",
        "- Both embedded engines use **256 shards**. Valkey uses a real loopback server, **pipeline 1** and **one I/O thread**. Client, engine and owned server processes share CPU affinity **0–7**.",
        "- Latency is randomly sampled approximately once per 64 operations. RSS/PSS is sampled approximately every 100 ms. Valkey resource totals include both the client process and server.",
        "- Each summary uses the median of its three trial rates. Ranges are the smallest and largest trial results. Sampled P99 is the median of three per-trial P99 values, not a pooled histogram or a confidence interval.", "",
        "Sources: [raw trial aggregates](results/engine-controls.csv), "
        "[frozen manifest](results/engine-controls.manifest.json), "
        "[36-cell numerical summary](results/engine-controls-summary.csv), "
        "[harness contracts](../../benchmarks/README.md), "
        "[host observations](provenance/host.json).", "",
    ]
    for threads in [1, 4]:
        lines.extend([
            f"## Throughput: {threads} client thread{'s' if threads != 1 else ''}", "",
            "Logical operations per second: **median (minimum–maximum trial)**, rounded to the nearest operation.", "",
            "| Workload | Nazo baseline | Kevy Embedded | Valkey |",
            "| --- | ---: | ---: | ---: |",
        ])
        for workload in WORKLOADS:
            values = []
            for engine in ENGINES:
                cell = cells[workload, threads, engine]
                values.append(f"{cell['median_ops_per_second']:,.0f} ({cell['min_ops_per_second']:,.0f}–{cell['max_ops_per_second']:,.0f})")
            lines.append(f"| {LABELS[workload]} | " + " | ".join(values) + " |")
        lines.append("")
    lines.extend([
        "## Sampled latency", "",
        "Median of the three sampled P99 values, in **microseconds**. The short trials and sampled tails describe this run; they do not establish long-duration tail behavior.", "",
        "| Workload | Clients | Nazo baseline | Kevy Embedded | Valkey |",
        "| --- | ---: | ---: | ---: | ---: |",
    ])
    for workload in WORKLOADS:
        for threads in [1, 4]:
            values = [f"{cells[workload, threads, engine]['median_sampled_p99_ns'] / 1000:.3f}" for engine in ENGINES]
            lines.append(f"| {LABELS[workload]} | {threads} | " + " | ".join(values) + " |")
    sample_counts = [int(row["samples"]) for row in rows]
    lines.extend([
        "", f"Per-trial latency sample counts range from **{min(sample_counts):,} to {max(sample_counts):,}**. "
        "The raw data preserves sample counts and sampled P99.9/max; small sample populations cannot provide a stable extreme-tail ranking.", "",
        "## Resource envelope", "",
        "These ranges span all six workloads and three repetitions for the specified engine/client count. "
        "They are an observed envelope, not a single-workload comparison. CPU is mean consumed cores within each trial; "
        "memory is the range of each trial's sampled peak, converted from KiB to MiB. Per-workload ranges are retained in the numerical summary.", "",
        "| Engine | Clients | CPU cores, range | Sampled peak RSS, MiB | Sampled peak PSS, MiB |",
        "| --- | ---: | ---: | ---: | ---: |",
    ])
    for engine in ENGINES:
        for threads in [1, 4]:
            selected = [row for row in rows if row["engine"] == engine and int(row["threads"]) == threads]
            cpu = [float(row["total_cpu_cores"]) for row in selected]
            rss = [int(row["sampled_total_peak_rss_kib"]) / 1024 for row in selected]
            pss = [int(row["sampled_total_peak_pss_kib"]) / 1024 for row in selected]
            lines.append(f"| {NAMES[engine]} | {threads} | {min(cpu):.2f}–{max(cpu):.2f} | {min(rss):.2f}–{max(rss):.2f} | {min(pss):.2f}–{max(pss):.2f} |")
    lines.extend([
        "", "## What the comparisons support", "",
        "Kevy's median read and live-TTL read throughput exceeds the Nazo baseline at both client counts in this screen. "
        "Nazo's median overwrite, integer-increment and successful-pair-transaction throughput is higher. "
        "NX ordering changes with client count: Nazo is higher with one client, Kevy with four. "
        "The trial ranges remain part of each comparison; these observations are not a universal ranking.", "",
        "The large transaction gap has an explicit implementation distinction: with 256 shards, the Kevy adapter "
        "calls `atomic_all_shards`, whereas Nazo locks the affected transaction shards. The benchmark does not "
        "quantify how much of the observed gap is caused by that difference. The tested contract is the successful "
        "isolated +1/−1 path on valid existing integers, not identical failure/rollback behavior. "
        "[Kevy adapter](../../benchmarks/src/kevy_reference.rs), "
        "[Nazo and Valkey operations](../../benchmarks/src/backend.rs).", "",
        "Valkey's rates include synchronous protocol and loopback transport with one outstanding request per client. "
        "They are not a Valkey capacity ceiling and do not isolate data-structure cost. No pipelined or server-side "
        "batched capacity result was measured in this screen.", "",
        "The embedded byte-read APIs borrow the payload; Valkey transfers a reply that the client parses. "
        "All three consume payload length and its first/last bytes. Live-TTL reads have an approximately "
        "one-hour expiry margin and therefore test live deadline checks, not a heavy expiry/reclamation workload. "
        "Overwrites replace an existing byte value through each engine's existing public API. "
        "[Workload definitions](../../benchmarks/src/main.rs), [measurement loop](../../benchmarks/src/runner.rs).", "",
        "## NX and recomputed correctness checks", "",
        "An NX logical operation includes the claim attempt and, for a winner, its GETDEL release. Rejected claims "
        "are successful decisions, not errors. The main throughput tables count both outcomes; the following table "
        "separates successful claims from rejections.", "",
        "| Engine | Clients | Median successful claims/s | Maximum rejection percentage in a trial |",
        "| --- | ---: | ---: | ---: |",
    ])
    for engine in ENGINES:
        for threads in [1, 4]:
            cell = cells["nx", threads, engine]
            lines.append(f"| {NAMES[engine]} | {threads} | {cell['median_claimed_per_second']:,.0f} | {100 * cell['max_rejected_fraction']:.6f}% |")
    lines.extend([
        "", "The analysis recomputes all of the following from the retained aggregates:", "",
        "- Complete ordered coverage of the manifest's 108 randomized jobs, with exactly repetitions 0, 1 and 2 in every cell.",
        "- Frozen source fingerprints, baseline equality for production/harness files, Rust/Kevy/Valkey versions and the recorded workload/timing settings.",
        "- Every rate equals successful operations divided by the recorded elapsed interval; attempted equals successful, errors are zero, and sampled quantiles are monotone.",
        "- Byte-read checksums equal `successful * 304` modulo 2^64; NX checksums equal `claimed * 304`, and `claimed + rejected == successful`. All single-client NX trials have zero rejections.",
        "- All 18 increment trials satisfy `integer_sum_after - integer_sum_before == successful`; all 18 transaction trials preserve the total integer sum.",
        "- All recorded RSS/PSS/CPU values are present, finite where applicable and nonnegative; each sampled PSS peak is no larger than its corresponding RSS peak.", "",
        "These aggregate checks verify the stated observations. Sum preservation alone is not a linearizability "
        "proof, and no crashes, durable commits or long-duration stability were tested here.", "",
        "## Reproduction and provenance", "",
        "From `research/data-layout`, recompute the summary and this document without running any engines:", "",
        "```bash", "python3 analysis/engine_summary.py", "```", "",
        "Use `--verify-local-binaries` when the original manifest executable paths are present to verify their "
        "recorded hashes as well. The analysis leaves the raw CSV unchanged. Full executable hashes and source "
        "fingerprints are retained in the input manifest.", "",
        f"- Raw CSV SHA-256: `{raw_hash}`.",
        f"- Input manifest SHA-256: `{manifest_hash}`.",
        f"- Benchmark binary SHA-256: `{manifest['binary_sha256']}`.",
        f"- Valkey server SHA-256: `{manifest['server_sha256']}`.", "",
    ])
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=ROOT / "results/engine-controls.csv")
    parser.add_argument("--manifest", type=Path, default=ROOT / "results/engine-controls.manifest.json")
    parser.add_argument("--summary", type=Path, default=ROOT / "results/engine-controls-summary.csv")
    parser.add_argument("--report", type=Path, default=ROOT / "ENGINE_CONTROLS.md")
    parser.add_argument("--verify-local-binaries", action="store_true")
    args = parser.parse_args()
    require(args.input.resolve() not in {args.summary.resolve(), args.report.resolve()}, "output cannot replace raw CSV")
    rows, groups, manifest, raw_hash = validate(args.input, args.manifest, args.verify_local_binaries)
    summaries = summarize(groups)
    text = report(rows, summaries, manifest, raw_hash, sha(args.manifest))
    args.summary.parent.mkdir(parents=True, exist_ok=True)
    with args.summary.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(summaries[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(summaries)
    args.report.write_text(text)
    require(sha(args.input) == raw_hash, "raw CSV changed during analysis")
    print(f"Validated {len(rows)} trials / {len(summaries)} cells; zero errors; all byte/NX/integer aggregate checks passed.")
    print(f"Raw CSV unchanged: {raw_hash}")
    print(f"Wrote {args.summary} and {args.report}")


if __name__ == "__main__":
    main()
