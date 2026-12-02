"""Report per-container medians without pooling different hardware or passes."""
import csv
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median


def cell(rows, metric, scale=1.0, digits=2):
    samples = [float(row[metric]) for row in rows if row.get(metric, "") != ""]
    return f"{median(samples) / scale:.{digits}f}" if samples else "–"


def report(path):
    groups = defaultdict(lambda: defaultdict(list))
    excluded = defaultdict(int)
    with path.open(newline="") as contents:
        for row in csv.DictReader(contents):
            if row["error"]:
                excluded[row["case"], row["arm"], row["error"].strip()] += 1
                continue
            groups[row["case"], row["arm"]][row["run_pass"]].append(row)
    print(f"\n## {path.name}\n")
    print("| Workload | Engine | Rounds | ops/s | CPU µs/op | RSS MiB | PSS MiB | Write P95 ms | Write P99 ms | Write P99.9 ms | Reopen ms | File MiB | Allocated MiB |")
    print("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
    for (case, arm), passes in sorted(groups.items()):
        throughput = passes["throughput"]
        latency = passes["latency"]
        print("| " + " | ".join([
            case, arm, f"{len(throughput)}/{len(latency)}",
            cell(throughput, "ops_s", digits=0), cell(throughput, "cpu_ns_op", 1e3),
            cell(throughput, "rss_kib", 1024), cell(throughput, "pss_kib", 1024),
            cell(latency, "write_p95_ns", 1e6), cell(latency, "write_p99_ns", 1e6),
            cell(latency, "write_p999_ns", 1e6), cell(throughput, "recovery_ns", 1e6),
            cell(throughput, "wal_bytes", 2**20),
            cell(throughput, "allocated_bytes", 2**20),
        ]) + " |")
    extra = []
    for (case, arm), passes in sorted(groups.items()):
        latency = passes["latency"]
        for role in ("read", "transaction"):
            if any(int(row[f"{role}_n"]) > 0 for row in latency):
                extra.append("| " + " | ".join([
                    case, arm, role, cell(latency, f"{role}_n", digits=0),
                    cell(latency, f"{role}_p95_ns", 1e3),
                    cell(latency, f"{role}_p99_ns", 1e3),
                    cell(latency, f"{role}_p999_ns", 1e3),
                ]) + " |")
    if extra:
        print("\n| Workload | Engine | Role | Samples/run | P95 µs | P99 µs | P99.9 µs |")
        print("|---|---|---|---:|---:|---:|---:|")
        print("\n".join(extra))
    if excluded:
        print()
        for (case, arm, error), count in sorted(excluded.items()):
            print(f"- {case}, {arm}, {count} rows. {error}")


if __name__ == "__main__":
    print("# Fixed-work synchronous durability results")
    print("\nThroughput, CPU and memory come from the untimed pass. Latency comes from the timed pass.")
    for item in sys.argv[1:]:
        report(Path(item))
