import csv, random, subprocess, sys
from pathlib import Path

base, candidate, output, cpu = sys.argv[1:]
workloads = [
    ("cycle", 16, 64, 1500000), ("cycle", 16, 4096, 3000000),
    ("cycle", 16, 524288, 1500000), ("fresh", 17, 64, 2500000),
    ("excess", 17, 4096, 700000),
]
with Path(output).open("w", newline="") as f:
    writer=csv.writer(f)
    writer.writerow("round variant mode key value cycles wall_ns cpu_ns samples p50_ns p99_ns p999_ns pss_kib fresh_input_pointer_retained".split())
    for r in range(10):
        order=list(range(len(workloads)))
        random.Random(31 + r).shuffle(order)
        for i in order:
            mode,key,value,count=workloads[i]
            builds=[("base",base),("candidate",candidate)]
            if (i + r) % 2: builds.reverse()
            for label,b in builds:
                data=subprocess.check_output(["taskset","-c",cpu,b,mode,str(key),str(value),str(count)],text=True)
                writer.writerow([r+1,label]+data.strip().split(","))
                f.flush()
