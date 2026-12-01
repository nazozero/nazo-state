#!/usr/bin/env python3
"""Generate the published tables from one row per measured panel."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import statistics as st


def load(file):
    return [json.loads(line) for line in Path(file).read_text().splitlines() if line.strip()]


def median(items):
    return st.median(items)


def pairs(rows, kind, mode, case=None, depth=None):
    by_round = defaultdict(dict)
    for row in rows:
        if row["record"] != kind or row["mode"] != mode:
            continue
        if case and row["case"] != case or depth and row["depth"] != depth:
            continue
        by_round[row["round"]][row["arm"]] = row
    return [(data["baseline"], data["dynamic"]) for data in by_round.values()]


def pair_med(matches, fn, digits=0):
    return " / ".join(f"{median(fn(row) for row in side):.{digits}f}" for side in zip(*matches))


def ratio(matches, fn, digits=3):
    return f"{median(fn(c) / fn(b) for b,c in matches):.{digits}f}"


def ns(row):
    return row["server_cpu_ns"] / row["ops"]


def rate(row):
    return row["ops"] * 1e6 / row["elapsed_ns"]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("timing")
    p.add_argument("alloc")
    a = p.parse_args()
    rows = load(a.timing)
    allocations = load(a.alloc)
    cases = rows[0]["cases"]
    print("# Service results\n")
    print("Cells with two values give baseline / candidate. CPU includes time spent in the server process in user and kernel mode. Timing ratios are medians of within-round candidate/baseline ratios. Each raw record retains both wall and client CPU time.\n")
    for mode in rows[0]["modes"]:
        print(f"## {mode.title()}\n")
        print("Depth 32 uses verified commands per second for throughput. At depth one, RTT extends from the client send through the verified reply. The single-client closed-loop observations have no independent scheduled-arrival queue.\n")
        print("| Request | Server ns/op, depth 32 | CPU ratio | kcmd/s, depth 32 | Rate ratio | Serial P95 µs | Serial P99 µs | Serial P99.9 µs |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|")
        for case in cases:
            piped = pairs(rows, "timed", mode, case, 32)
            serial = pairs(rows, "timed", mode, case, 1)
            tails = [pair_med(serial, lambda r,q=q:r[f"rtt_p{q}_ns"]/1000, 1) for q in (95,99,99.9)]
            print("|", " | ".join([case, pair_med(piped,ns),ratio(piped,ns),pair_med(piped,rate,1),ratio(piped,rate),*tails]), "|")
        print("\nAllocator counts come from separate runs with the glibc interposer. Reallocation counts add one call and the full requested new size. Free counts omit null pointers. Byte totals measure requested bytes and can include multiple requests for the same block.\n")
        print("| Request | Alloc/realloc calls per command | Requested bytes per command | Non-null free calls per command |")
        print("|---|---:|---:|---:|")
        for case in cases:
            matches = pairs(allocations, "allocator", mode, case)
            values = [pair_med(matches,lambda r:sum(r[f] for f in ("malloc","calloc","aligned","realloc"))/r["ops"],2),
                      pair_med(matches,lambda r:r["requested_bytes"]/r["ops"],2),
                      pair_med(matches,lambda r:r["free_nonnull"]/r["ops"],2)]
            print("|", " | ".join([case,*values]), "|")
        residual = [r for r in allocations if r["record"] == "allocator" and r["mode"] == mode and r["arm"] == "dynamic"
                    and any(r[k] for k in ("malloc", "calloc", "realloc", "aligned", "free_nonnull"))]
        if residual:
            print("\nNonzero counts in candidate diagnostic windows (exact totals before per-command rounding):\n")
            for r in residual:
                print(f"- Round {r['round']} {r['case']}, {r['ops']} commands: "
                      + ", ".join(f"{k}={r[k]}" for k in ("malloc","calloc","realloc","aligned","free_nonnull","requested_bytes") if r[k]) + ".")
        print("\n| Server sample | RSS KiB | PSS KiB | Executable mapping RSS KiB | Executable mapping PSS KiB |")
        print("|---|---:|---:|---:|---:|")
        for kind in ("get_only_memory","final_memory"):
            matches = pairs(rows,kind,mode)
            cols = [pair_med(matches,lambda r,f=f:r["server"][f],1) for f in ("Rss_KiB","Pss_KiB","elf_exec_Rss_KiB","elf_exec_Pss_KiB")]
            print("|", " | ".join([kind,*cols]), "|")
        print()


if __name__ == "__main__":
    main()
