import csv,itertools,random,subprocess,sys
from pathlib import Path
base,candidate,output,cpu=sys.argv[1:]
orders=list(itertools.permutations([("base",base),("base_repeat",base),("candidate",candidate)]))*2
random.Random(314159).shuffle(orders)
with Path(output).open("w",newline="") as f:
    writer=csv.writer(f)
    writer.writerow("round order variant mode key value cycles wall_ns cpu_ns samples p50_ns p99_ns p999_ns pss_kib fresh_input_pointer_retained".split())
    for r, order in enumerate(orders):
        for position,(variant,binary) in enumerate(order):
            out=subprocess.check_output(["taskset","-c",cpu,binary,"cycle","16","4096","6000000"],text=True)
            writer.writerow([r+1,position+1,variant]+out.strip().split(","))
            f.flush()
