"""Export and cross-check the evidence recovered for this fixed U51 campaign. Starts no workers."""
import argparse
import csv
import gzip
import hashlib
import json
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path


def csv_rows(path):
    with path.open(newline="") as stream:
        return list(csv.DictReader(stream))


def write_rows(path, rows, columns=None):
    fields = columns or list(dict.fromkeys(field for row in rows for field in row))
    with path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(script, *args, json_output=False):
    output = subprocess.check_output([sys.executable, "-B", str(script), *map(str, args)], text=True)
    return json.loads(output) if json_output else None


def enrich_closed(row, measurement, warmup):
    for field in ("read_operations", "write_operations", "churn_pairs", "transactions", "errors",
                  "process_cpu_wall_window_ns", "worker_cpu_ns", "server_cpu_ns"):
        row[field] = measurement[field]
    row.update(completed=measurement["operations"], cpu_denominator_completed=measurement["operations"],
               calling_process_cpu_ns=measurement["client_cpu_ns"], warmup_operations=warmup["operations"],
               measurement_elapsed_seconds=measurement["elapsed_seconds"],
               aggregate_tail_samples=measurement["latency"]["samples"])
    for party, name in (("client", "calling_process"), ("server", "server")):
        for phase in ("before", "after", "sampled_peak"):
            snapshot = measurement[f"{party}_{phase}"] or {}
            for metric in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
                row[f"{name}_{phase}_{metric}"] = snapshot.get(metric)


def export(replay, summary_tool, archive_tool, out):
    out.mkdir(parents=True, exist_ok=True)
    plans = sorted(path for path in (replay / "plans").glob("*.json.gz") if path.name != "durable.json.gz")
    assert len(plans) == 7
    suites = {}
    archives = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        # An empty view denotes an absent evidence directory, never a physical non-start.
        for path in plans:
            label = path.name.removesuffix(".json.gz")
            dst = tmp / "views" / label
            dst.mkdir(parents=True)
            (dst / "plan.json").write_bytes(gzip.decompress(path.read_bytes()))
            originals = replay / "originals" / label / "runs"
            if originals.exists():
                (dst / "runs").symlink_to(originals, target_is_directory=True)
            suites[label] = dst
            package = tmp / "packages" / label
            run(archive_tool, dst, package)
            suite_name = json.loads((dst / "plan.json").read_bytes())["suite"]
            result = run(replay / "v/archive_check.py", package / f"{suite_name}-archive.json",
                         replay / "derived/input-hashes.csv", label, json_output=True)
            archives.append({key: result[key] for key in
                             ("plan", "plan_sha256", "expected", "in_archive", "matched_independent_receipts", "failed_ids")}
                            | {"missing_receipts": len(result["missing_ids"])})
        run(summary_tool, *suites.values(), "--out", out)
        processes = csv_rows(out / "stock-processes.csv")
        assert len(processes) == len({row["id"] for row in processes}) == 1274
        phases = []
        counts = Counter()
        for row in processes:
            label = "durable-volume" if row["suite"] == "durable" else row["suite"]
            folder = suites[label] / "runs" / row["id"]
            attempt = folder / "attempt.json"
            receipt = folder / "receipt.json"
            row["active_plan"] = label
            row["attempt_sha256"] = digest(attempt) if attempt.is_file() else ""
            row["receipt_sha256"] = digest(receipt) if receipt.is_file() else ""
            if not receipt.is_file():
                row["evidence_disposition"] = "attempt_only" if attempt.is_file() else "neither_attempt_nor_receipt"
                row["original_host_outcome"] = "unknown_after_start" if attempt.is_file() else "unknown_including_start"
            else:
                assert row["status"] == "recorded"
                row["evidence_disposition"] = "verified_completed"
                row["original_host_outcome"] = "completed"
                stdout = folder / "stdout.jsonl"
                row["stdout_sha256"] = digest(stdout)
                raw = [json.loads(line) for line in stdout.read_bytes().splitlines() if line.strip()]
                if row["pass_name"] == "observer":
                    for phase in raw:
                        keys = ("engine", "mode", "ops", "samples", "wall_ns", "process_ns", "worker_ns",
                                "p95_ns", "p99_ns", "p999_ns")
                        phases.append({"id": row["id"], "rep": row["rep"], **{k: phase[k] for k in keys},
                                       "throughput": phase["ops"] * 1e9 / phase["wall_ns"],
                                       "cpu_ns_per_op": phase["process_ns"] / phase["ops"]})
                else:
                    assert row["pass_name"] != "open", "frozen archive has no completed stock open rows"
                    result = raw[0]["result"]
                    enrich_closed(row, result["measurement"], result["warmup"])
            counts[row["evidence_disposition"]] += 1
        write_rows(out / "stock-processes.csv", processes)
        write_rows(out / "stock-observer-phases.csv", phases)
        write_rows(out / "stock-open-windows.csv", [], ["id", "window", "rep", "engine", "work", "duration_ms"])
    cross = run(replay / "v/process_crosscheck.py", "--plan-dir", replay / "plans", "--u-dir", out,
                "--runs-root", replay / "originals", json_output=True)
    pairs = run(replay / "v/u_crosscheck.py", replay / "derived/pairs.csv", out / "stock-paired.csv", json_output=True)
    assert not any(cross[k] for k in ("discrepancies", "extra_windows", "extra_processes", "extra_observer_phases"))
    assert not pairs["discrepancies"]
    assert sum(item["matched_independent_receipts"] for item in archives) == counts["verified_completed"]
    summary = {"disposition": counts, "stock_receipts_missing": len(processes) - counts["verified_completed"],
               "physical_outcomes_without_terminal_evidence": "unknown",
               "process_crosscheck": cross, "pair_crosscheck": pairs, "archive_checks": archives}
    (out / "crosschecks.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", type=Path)
    parser.add_argument("stock_summary", type=Path)
    parser.add_argument("archive_suite", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(*(path.resolve() for path in (args.replay, args.stock_summary, args.archive_suite, args.output)))
