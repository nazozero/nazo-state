"""Last-written versus earliest-observed bucket; X repeats the unmodified A executable."""
import csv
import itertools
import os
import statistics
import subprocess
import sys

a,b,c,dest = sys.argv[1:]
arms = {"A":a, "X":a, "B":b, "C":c}
# Balanced for position and first-order carryover; a second block reverses each order.
orders = ["ABXC", "BCAX", "CXBA", "XACB"]
orders += [order[::-1] for order in orders]
cpu = min(os.sched_getaffinity(0))
cases = [
    ("stale",131072,512,1), ("directory",131072,512,1),
    ("burst",131072,384,1), ("dense",65536,256,1),
    ("read",1048576,1048576,64), ("read-ttl",1048576,1048576,64),
    ("renew-future",131072,1048576,64),
]
with open(dest, "w", newline="") as out:
    writer=csv.writer(out)
    writer.writerow("round arm mode rows rounds shards wall_ns cpu_ns p99_ns examined removed pss_kib".split())
    for mode,rows,rounds,shards in cases:
        pairs=[]
        for r,order in enumerate(orders):
            row={}
            for arm in order:
                args = ["taskset","-c",str(cpu),arms[arm],mode,*map(str,(rows,rounds,shards))]
                vals=subprocess.check_output(args,text=True).strip().split(",")
                writer.writerow([r,arm,*vals]); out.flush()
                row[arm]=list(map(int,vals[4:]))
            pairs.append(row)
        for arm in "XBC":
            def div(col):
                # schedstat may not advance across a sub-millisecond window.
                valid=[r[arm][col]/r["A"][col] for r in pairs if r[arm][col] and r["A"][col]]
                return round(statistics.median(valid),4) if len(valid)>=5 else "below-resolution"
            print(mode,arm,"/A wall CPU P99",div(0),div(1),div(2),"examined",
                  statistics.median(r[arm][3] for r in pairs),flush=True)
