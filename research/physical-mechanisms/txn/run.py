"""Run after compiling guard.rs. Each block rotates the implementations."""
import csv
import os
import random
import subprocess
import sys

modes = ["eager", "prefix", "probe", "retain"]
workloads = ["spread_reject", "spread_accept", "hot_reject", "hot_accept",
             "read_heavy", "pair", "single_thread", "one_shard"]
writer = csv.writer(sys.stdout, lineterminator="\n")
header = "round,workload,mode,workers,ops,seed,ops_s,cpu_ns_op,p99_ns,locks,restarts,failed,reads,samples".split(",")
if "--bridge" in sys.argv:
    modes = ["eager", "probe", "adapt"]
    workloads += ["phases", "alternating"]
    header += ["probes"]
if "--controls" in sys.argv:
    workloads = ["single_accept", "pure_read"]
writer.writerow(header)
for rep in range(int(os.environ.get("ROUNDS", "6"))):
    cases = list(workloads)
    random.Random(8901 + rep).shuffle(cases)
    for case in cases:
        order = list(modes)
        random.Random(7100 + workloads.index(case)).shuffle(order)
        offset = rep % len(order)
        order = order[offset:] + order[:offset]
        workers = 1 if case in ('single_thread', 'single_accept') else 6
        ops = int(os.environ.get("PER_WORKER", "24000"))
        seed = 853 + rep * 13007 + workloads.index(case)
        # Production maps choose a random hash state. All variants in each real
        # API block get the same instance, reset before every timed interval.
        groups = [order] if "--bridge" in sys.argv else [[m] for m in order]
        for group in groups:
            out = subprocess.check_output([sys.argv[1], ",".join(group), case, str(ops), str(seed)], text=True)
            for mode, row in zip(group, out.splitlines(), strict=True):
                vals = row.split(",")
                if "--bridge" in sys.argv:
                    vals[3:5] = ["", ""]  # No counters in the production locks.
                writer.writerow([rep+1,case,mode,workers,ops*workers,seed,*vals])
            sys.stdout.flush()
