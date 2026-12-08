"""Production ByteStore path, two release binaries, six paired orders and phase memory."""
import csv
import os
import statistics
import subprocess
import sys

c,d,dest=sys.argv[1:]
arms={"C":c,"D":d}
with open(dest,"w",newline="") as f:
    writer=csv.writer(f)
    writer.writerow("round arm phase n shards wall_ns examined removed pss_kib hwm_kib".split())
    for n,shards in [(0,65536),(131072,1),(1048576,64)]:
        allrows={}
        for r in range(6):
            for arm in ("CD" if r%2==0 else "DC"):
                exe=arms[arm]
                out=subprocess.check_output(["taskset","-c",str(min(os.sched_getaffinity(0))),exe,str(n),str(shards)],text=True)
                for line in out.strip().splitlines():
                    phase,*s=line.split(",")
                    v=list(map(int,s))
                    writer.writerow([r,arm,phase,n,shards,*v])
                    allrows.setdefault(phase,{}).setdefault(r,{})[arm]=v
                f.flush()
        for phase,data in allrows.items():
            p=list(data.values())
            def med(a,i): return statistics.median(x[a][i] for x in p)
            relative=statistics.median(x["D"][0]/x["C"][0] for x in p)
            print(n,shards,phase,"wall D/C",round(relative,4),"examined",med("C",1),med("D",1),
                  "PSS C/D",med("C",3),med("D",3),"HWM C/D",med("C",4),med("D",4),flush=True)
