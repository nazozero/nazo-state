"""Same executable, independent processes, with original or 64 B table backing alignment."""
import json
import os
from pathlib import Path
import subprocess
import sys
from route_panel import digest

exe, output = map(Path, sys.argv[1:])
output.mkdir()
jobs = []
for keys, threads in [(8192, 4), (65536, 4), (524288, 4), (65536, 1)]:
    for rep in range(6):
        for mode in ("throughput", "latency"):
            for align in (("stock","64") if rep % 2 == 0 else ("64","stock")):
                n = 1048576 if mode == "throughput" else 262144
                cmd = ["taskset","-c","10,12,14,16,18",str(exe),"--engine","nazo","--mode","memory",
                       "--workload","read","--threads",str(threads),"--keys",str(keys),
                       "--shards","256","--payload","64","--pass",mode,"--seconds","0.001","--warmup","0.001",
                       "--fixed-batches",str(n//threads),"--fixed-warmup-batches",str(32768//threads),
                       "--seed", str(934765 + rep)]
                jobs.append(dict(keys=keys,threads=threads,rep=rep,mode=mode,align=align,n=n,cmd=cmd))
(output/"plan.json").write_text(json.dumps({"exe":digest(exe),"script":digest(Path(__file__)),
                                            "jobs":jobs},separators=(",",":"))+"\n")
with (output/"rounds.jsonl").open("x") as log:
    for j in jobs:
        p = subprocess.run(j["cmd"],env=os.environ | {"NAZO_BUCKET_ALIGN":j["align"]},capture_output=True,check=True)
        geo=json.loads(p.stderr)
        assert geo["stride"] == 64 and sum(geo["shards"]) == 256
        if j["align"] == "64":
            assert geo["shards"][0] == 256
        out=json.loads(p.stdout)["result"]
        m=out["measurement"]
        assert out["oracle"]["passed"] and m["errors"] == 0 and m["operations"] == j["n"]
        assert m["elapsed_seconds"] == max(w["elapsed_seconds"] for w in m["workers"]) > 0.001
        row={k:v for k,v in j.items() if k!="cmd"}
        row.update({k:m[k] for k in ["elapsed_seconds","operations_per_second","total_cpu_ns_per_operation",
                                      "client_sampled_peak","latency"]})
        print(json.dumps({**row,**geo},separators=(",",":")),file=log,flush=True)
