from pathlib import Path
import csv, statistics, json
from collections import defaultdict
root=Path(__file__).resolve().parent
rows=list(csv.DictReader((root/"explicit/rounds.csv").open()))
assert len(rows)==168
metrics={"op/s":lambda r:1e9*int(r['n'])/int(r['wall_ns']),"CPU ns/op":lambda r:int(r['cpu_ns'])/int(r['n']),"RSS KiB":lambda r:int(r['rss_kib']),"PSS KiB":lambda r:int(r['pss_kib']),**{k+" ns":lambda r,k=k:int(r[k+"_ns"]) for k in ["p95","p99","p999"]}}
summary={}
for op,size in sorted({(r["op"],r["size"]) for r in rows}):
    key=f"{op}/{size}"
    summary[key]={}
    for name,f in metrics.items():
        role="tail" if name.startswith("p") else "capacity"
        cells={(r['arm'],int(r['round'])):r for r in rows if r["op"]==op and r["size"]==size and r['role']==role}
        assert len(cells)==12
        old=[f(cells["old",i]) for i in range(1,7)]
        new=[f(cells["new",i]) for i in range(1,7)]
        ratios=[y/x for x,y in zip(old,new)]
        summary[key][name]={"old":statistics.median(old),"new":statistics.median(new),"ratio":statistics.median(ratios),"range":[min(ratios),max(ratios)],"n":int(cells["old",1]["n"])}
life=defaultdict(dict)
for r in csv.DictReader((root/"explicit/lifecycle.csv").open()):
    life[r["size"],r["role"]][r["arm"],int(r["round"])]=r
for (size,role),rs in life.items():
    assert len(rs)==12
    summary[f"lifecycle/{size}/{role}"]={}
    for m in ["wal_bytes","open_ns","open_cpu_ns","rss_kib","pss_kib","checkpoint_ns","checkpoint_open_ns"]:
        a=[int(rs["old",i][m]) for i in range(1,7)];b=[int(rs["new",i][m]) for i in range(1,7)]
        ratios=[y/x for x,y in zip(a,b)]
        summary[f"lifecycle/{size}/{role}"][m]={"old":statistics.median(a),"new":statistics.median(b),"ratio":statistics.median(ratios),"range":[min(ratios),max(ratios)]}
(root/"summary.json").write_text(json.dumps(summary,indent=2)+"\n")
for key,v in summary.items():
    print(key, ' '.join(f"{k}={m['ratio']:.3f}" for k,m in v.items()))
