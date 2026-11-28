#!/usr/bin/env python3
"""Build exact median/range tables from retained component trial aggregates."""
import argparse
import collections
import csv
import json
from pathlib import Path
import statistics


ORDER = ["read_no_ttl", "read_ttl", "renew_extend", "renew_shorten",
         "renew_extend_lifecycle", "one_due_sweep", "sparse_sweep",
         "dense_sweep", "no_due_sweep", "renew_min_sweep"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    manifest = json.loads((args.directory / "manifest.json").read_text())
    with (args.directory / "trials.csv").open() as file:
        rows = list(csv.DictReader(file))
    groups = collections.defaultdict(list)
    for row in rows:
        key = (int(row["n"]), int(row["cells"]), row["partition"], row["scenario"], row["engine"])
        groups[key].append(row)
    summaries = []
    for key, values in sorted(groups.items()):
        n, cells, partition, scenario, engine = key
        durations = [float(row["ns_per_op"]) for row in values]
        entry = dict(n=n, cells=cells, partition=partition, scenario=scenario, engine=engine,
                     trials=len(values), ns_per_op_median=statistics.median(durations),
                     ns_per_op_min=min(durations), ns_per_op_max=max(durations))
        for column in ["elapsed_ns", "examined", "removed", "cell_visits", "summary_reads",
                       "summary_writes", "summary_nodes", "table_capacity", "resident", "timer_nodes"]:
            entry[column + "_median"] = statistics.median(int(row[column]) for row in values)
        rss = [int(row["process_high_water_kib"]) for row in values
               if row["process_high_water_kib"] not in ["", "None", "null"]]
        entry["process_high_water_kib_median"] = statistics.median(rss) if rss else None
        summaries.append(entry)
    with (args.directory / "summary.csv").open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(summaries[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(summaries)

    lookup = {(r["n"], r["cells"], r["partition"], r["scenario"], r["engine"]): r for r in summaries}
    lines = ["# Component measurements", "",
             f"Source commit: `{manifest['source_commit']}`. All {len(rows)} retained trials are in `trials.csv`.", "",
             "Units below are ns per timed API operation (median, with minimum–maximum across trials).",
             "A sweep-only row measures a complete sweep; `renew_min_sweep` averages a mixed renewal/sweep sequence.",
             "`renew_extend_lifecycle` includes renewal and both final cleanup calls. These rows are not interchangeable.", "",
             "Tree/flat is the same-layout comparison. Heap also changes placement and indirection.",
             "These sequential volatile component timings do not establish a full-engine concurrency or durability gain.", ""]
    for n, cells, partition in sorted({key[:3] for key in lookup}):
        lines += [f"## n={n:,}; cells={cells:,}; {partition}", "",
                  "| Scenario | Flat ns/op [range] | Global-flat ns/op [range] | Tree ns/op [range] | Global-flat / tree | Heap ns/op [range] |",
                  "| --- | ---: | ---: | ---: | ---: | ---: |"]
        for scenario in ORDER:
            flat = lookup.get((n, cells, partition, scenario, "flat"))
            tree = lookup.get((n, cells, partition, scenario, "tree"))
            heap = lookup.get((n, cells, partition, scenario, "heap"))
            global_flat = lookup.get((n, cells, partition, scenario, "global"))
            if not flat or not tree:
                continue
            def fmt(row):
                if row is None:
                    return "—"
                return f"{row['ns_per_op_median']:,.2f} [{row['ns_per_op_min']:,.2f}–{row['ns_per_op_max']:,.2f}]"
            ratio = (global_flat or flat)["ns_per_op_median"] / tree["ns_per_op_median"]
            ratio_text = f"{ratio:.3f}×" if global_flat else f"n/a (flat/tree {ratio:.3f}×)"
            lines.append(f"| {scenario} | {fmt(flat)} | {fmt(global_flat)} | {fmt(tree)} | {ratio_text} | {fmt(heap)} |")
        lines += ["", "Ratios above 1 mean the tree took less time for this specific measured sequence; they are not overall scores.", ""]
    lines += ["## Counter interpretation", "",
              "`examined` counts resident records passed to filtering, or expired heap roots removed; it omits empty buckets and heap repair reads.",
              "`summary_reads` counts eligibility probes; `summary_writes` counts logical auxiliary-slot changes, not CPU loads/stores or cache lines.",
              "`cell_visits` follows each engine's documented definition. RSS is the whole process including the harness, not index bytes.",
              "No P99 operation latency or hardware-cache-miss claim follows from these aggregate measurements.", ""]
    (args.directory / "summary.md").write_text("\n".join(lines))
    print(f"Summarized {len(rows)} trials into {len(summaries)} groups")


if __name__ == "__main__":
    main()
