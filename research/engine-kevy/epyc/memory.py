"""Second environment, six discriminating original public-API cells. No full #86 matrix."""
from pathlib import Path
import argparse,itertools,json,os,subprocess
from native_panel import closed,digest
p=argparse.ArgumentParser();p.add_argument("root",type=Path);p.add_argument("out",type=Path);a=p.parse_args()
a.bin=a.root.resolve();a.base="parent";a.mask=",".join(map(str,sorted(os.sched_getaffinity(0))[:5]))
cells=[("read",4,64,65536),("read",4,4096,8192),("miss",4,64,65536),("mixed20",4,64,65536),("changing_write",4,4096,65536),("read",1,64,8192)]
jobs=[closed(a,c,arm,rep,obs) for c in cells for rep,order in enumerate(itertools.permutations(("parent","lazy","kevy"))) for obs in ("throughput","latency") for arm in order]
a.out.mkdir()
(a.out/"plan.json").write_text(json.dumps(dict(elfs={k:digest(a.bin/(k+"-accept")) for k in ("parent","lazy")},runner=digest(Path(__file__)),jobs=jobs),separators=(",",":"))+"\n")
with (a.out/"rounds.jsonl").open("x") as f:
    for j in jobs:
        r=json.loads(subprocess.check_output(j["cmd"]))["result"]
        m=r["measurement"]
        assert r["oracle"]["passed"] and not m["errors"] and m["operations"]==j["n"]
        assert m["elapsed_seconds"]==max(m["maintenance_completion_seconds"],*[w["elapsed_seconds"] for w in m["workers"]])>.001
        row={k:v for k,v in j.items() if k!="cmd"}
        fields=("operations_per_second","total_cpu_ns_per_operation","client_sampled_peak","latency","read_latency","write_latency")
        print(json.dumps({**row,**{k:m[k] for k in fields},"passed":True},separators=(",",":")),file=f,flush=True)
