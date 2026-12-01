#!/usr/bin/env python3
import sys
from summarize import load, pairs, ns, rate, ratio, pair_med

rows = load(sys.argv[1])
print("# Repeated-key replication\n" if rows[0]["case_order"] == ["same_x63"] else "# Longer low-arity replication\n")
print("Each depth-32 case contains 262,144 verified requests per process. The six ratios in each row give the rounds in execution order. Wall throughput includes client and server work.\n")
print("| Backend | Request | CPU ns/op baseline / candidate | Paired CPU ratio | CPU ratios by round | kcmd/s baseline / candidate | Paired rate ratio |")
print("|---|---|---:|---:|---|---:|---:|")
for mode in ("memory", "sync"):
    for case in rows[0]["case_order"]:
        matches = pairs(rows, "timed", mode, case, 32)
        ratios = ", ".join(f"{ns(b) / ns(a):.3f}" for a,b in matches)
        print("|", " | ".join([mode,case,pair_med(matches, ns),ratio(matches, ns),ratios,pair_med(matches,rate,1),ratio(matches,rate)]), "|")
