"""One-ELF ordinary hash prefix setup control, including mixed workloads."""
import argparse
import itertools
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from native_panel import closed, digest

def main():
    p=argparse.ArgumentParser()
    p.add_argument("bin",type=Path)
    p.add_argument("out",type=Path)
    a=p.parse_args()
    a.base="lock"
    a.mask="10,12,14,16,18"
    exe=a.bin/"lock-accept"
    cells=[("read",4,64,65536),("read",1,64,65536),("miss",4,64,65536),
           ("read",4,64,8192),("mixed20",4,64,65536),("changing_write",4,4096,65536)]
    jobs=[]
    for cell in cells:
        for i,arms in enumerate(itertools.permutations(("stock","prefix","kevy"))):
            for mode in ("throughput","latency"):
                for arm in arms:
                    j=closed(a,cell,("kevy" if arm=="kevy" else "lock"),i,mode)
                    j["arm"]=arm
                    jobs.append(j)
    a.out.mkdir()
    names=("native_panel.py","hash-prefix/panel.py","hash-prefix/prepare.py","hash-prefix/prefix.rs")
    parent=Path(__file__).resolve().parents[1]
    meta={"elf":digest(exe),"cpu_max":Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
          "sources":{n:digest(parent/n) for n in names},"jobs":jobs}
    (a.out/"plan.json").write_text(json.dumps(meta,separators=(",",":"))+"\n")
    with (a.out/"rounds.jsonl").open("x") as log:
        for j in jobs:
            cp=subprocess.run(j["cmd"],env=os.environ|{"SHARD_LOCK":"std" if j["arm"]=="prefix" else "stock"},capture_output=True,check=True)
            result=json.loads(cp.stdout)["result"]
            m=result["measurement"]
            assert m["operations"]==j["n"] and m["errors"]==0 and result["oracle"]["passed"]
            assert m["elapsed_seconds"]==max(m["maintenance_completion_seconds"],*[w["elapsed_seconds"] for w in m["workers"]])>.001
            assert result["warmup"]["operations"]==32768
            row={k:v for k,v in j.items() if k!="cmd"}
            fields=["operations_per_second","total_cpu_ns_per_operation","client_sampled_peak","latency","read_latency","write_latency","read_operations","write_operations"]
            print(json.dumps({**row,**{k:m[k] for k in fields},"oracle":result["oracle"]},separators=(",",":")),file=log,flush=True)

if __name__=="__main__":
    main()
