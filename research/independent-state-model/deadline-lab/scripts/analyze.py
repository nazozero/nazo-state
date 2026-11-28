#!/usr/bin/env python3
"""Recompute every report number from compact per-run evidence."""
import argparse
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    with (args.input / "timings.csv").open() as stream:
        timings = list(csv.DictReader(stream))
    with (args.input / "work.csv").open() as stream:
        work = {(int(r["n"]), r["scenario"], r["kind"]): r for r in csv.DictReader(stream)}
    groups = defaultdict(list)
    for row in timings:
        assert int(row["lifecycle_ns"]) == int(row["elapsed_ns"]) + int(row["drain_ns"])
        groups[(int(row["n"]), row["scenario"], row["kind"])].append(row)
    for key, rows in groups.items():
        assert len({r["rep"] for r in rows}) == len(rows)
        assert key in work
    cases = sorted({(n, scenario) for n, scenario, _ in groups})
    metrics = ["elapsed_ns", "lifecycle_ns", "setup_ns", "set_ns", "cleanup_ns", "max_cleanup_ns", "drain_ns"]
    stats = {key: {metric: median(int(row[metric]) for row in rows) for metric in metrics}
             for key, rows in groups.items()}
    lines = ["# Recomputed component measurements", "",
             "All times below are medians in milliseconds. Active time includes all requested",
             "updates and cleanup. Lifecycle adds the same run's mandatory final drainage",
             "before taking its median. Setup is separately reported in the complete table.", "",
             "These are fixed-slot sequential component results, not whole-engine results.",
             "No originality, production tail latency or hardware-counter claim follows.", "",
             "## Candidate against strongest measured control", "",
             "Ratios are candidate time / control time; smaller than 1 means candidate is faster.", "",
             "| Slots | Scenario | Best active control | Control ms | Coverage ms | Ratio | Best lifecycle control | Control ms | Coverage ms | Ratio |",
             "|---:|---|---|---:|---:|---:|---|---:|---:|---:|"]
    for n, scenario in cases:
        keys = [key for key in groups if key[:2] == (n, scenario) and key[2] != "coverage_tree"]
        active = min(keys, key=lambda k: stats[k]["elapsed_ns"])
        life = min(keys, key=lambda k: stats[k]["lifecycle_ns"])
        candidate = stats[(n, scenario, "coverage_tree")]
        lines.append(f"| {n:,} | {scenario} | {active[2]} | {stats[active]['elapsed_ns']/1e6:.6f} | "
                     f"{candidate['elapsed_ns']/1e6:.6f} | {candidate['elapsed_ns']/stats[active]['elapsed_ns']:.3f} | "
                     f"{life[2]} | {stats[life]['lifecycle_ns']/1e6:.6f} | {candidate['lifecycle_ns']/1e6:.6f} | "
                     f"{candidate['lifecycle_ns']/stats[life]['lifecycle_ns']:.3f} |")
    lines += ["", "## Coverage ablation and exact work", "",
              "Compare coverage to the same group-tree geometry, without its bitmap/minimum.", "",
              "| Slots | Scenario | Coverage / block-tree active | Coverage / block-tree lifecycle | Coverage active record reads | Block-tree active record reads | Coverage metadata bytes | Block-tree metadata bytes |",
              "|---:|---|---:|---:|---:|---:|---:|---:|"]
    for n, scenario in cases:
        ckey, bkey = (n, scenario, "coverage_tree"), (n, scenario, "block_tree")
        c, b = stats[ckey], stats[bkey]
        cw, bw = work[ckey], work[bkey]
        lines.append(f"| {n:,} | {scenario} | {c['elapsed_ns']/b['elapsed_ns']:.3f} | "
                     f"{c['lifecycle_ns']/b['lifecycle_ns']:.3f} | {int(cw['record_reads']):,} | "
                     f"{int(bw['record_reads']):,} | {int(cw['metadata_bytes']):,} | {int(bw['metadata_bytes']):,} |")
    lines += ["", "## Complete medians and dispersion", "",
              "MAD/median is median absolute deviation of active time divided by its median.",
              "Range is all retained repetitions; no outliers were removed.", "",
              "| Slots | Scenario | Variant | Active ms | Lifecycle ms | Setup ms | Set ms | Cleanup ms | Largest cleanup median ms | Drain ms | Active MAD / median | Active min–max ms |",
              "|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|"]
    for key in sorted(stats):
        n, scenario, kind = key
        s = stats[key]
        values = [int(row["elapsed_ns"]) for row in groups[key]]
        mad = median(abs(x-s["elapsed_ns"]) for x in values) / s["elapsed_ns"]
        fields = " | ".join(f"{s[m]/1e6:.6f}" for m in metrics)
        lines.append(f"| {n:,} | {scenario} | {kind} | {fields} | {mad:.3%} | "
                     f"{min(values)/1e6:.6f}–{max(values)/1e6:.6f} |")
    args.output.write_text("\n".join(lines) + "\n")
    print(f"Wrote {args.output}; {len(timings)} timed rows, {len(groups)} variant/case groups")


if __name__ == "__main__":
    main()
