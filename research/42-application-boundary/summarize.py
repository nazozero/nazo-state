"""Recompute within-round contrasts and ranges. No pooling across panels or rounding inputs."""
import csv
import statistics
import sys
from pathlib import Path
from collections import defaultdict

fields=["throughput","cpu","worker_cpu","full_wall","full_cpu","rss","pss","api95","api99","api999","req95","req99","req999"]
def value(r, k):
    n=int(r["operations"])
    if k=="throughput":
        return n*1e9/int(r["wall_ns"])
    col={"cpu":"cpu_ns","worker_cpu":"worker_cpu_ns","full_wall":"case_wall_ns","full_cpu":"case_cpu_ns",
         "rss":"rss_kib","pss":"pss_kib","api95":"api_p95","api99":"api_p99","api999":"api_p999",
         "req95":"request_p95","req99":"request_p99","req999":"request_p999"}[k]
    return float(r[col])/(n if k in ("cpu","worker_cpu") else 1) if r[col] else None
def pack(rows, axis):
    return {r[axis]:r for r in rows}
def summarize(path):
    rows=list(csv.DictReader(path.open()))
    idx=defaultdict(list)
    seen=set()
    for r in rows:
        fixed=(r["family"],r["work"],int(r["keys"]),int(r["operations"]))
        condition=(r["path"],r["history"],r["arena"])
        a=(*fixed,*condition,r["engine"],r["rep"])
        assert a not in seen and r["errors"]=="0" and r["operations"]==r["checked_calls"]
        seen.add(a)
        idx[(*fixed,"engines","-".join(condition),r["rep"])].append(r)
        idx[(*fixed,"within",r["engine"],r["rep"])].append(r)
    groups=defaultdict(list)
    for (fam,work,keys,n,kind,which,rep),a in idx.items():
        if kind=="engines":
            pairs=[("nazo/kevy","nazo","kevy", "engine")]
        elif fam in ("dispatch","tail"):
            pairs=[("single/generic","single","generic","path")]
        elif fam=="history":
            pairs=[(x+"/"+y,x,y,"history") for x,y in (("target","other"),("target","none"),("other","none"))]
        elif fam=="previous":
            pairs=[(x+"/"+y,x,y,"history") for x,y in (("target","other"),("independent_target","independent_other"),
                ("target","independent_target"),("independent_target","none"),("target","none"))]
        elif fam=="arena":
            pairs=[("one/default","one","default","arena")]
        for label,l,r,axis in pairs:
            by=pack(a,axis)
            assert len(a)==len(by)
            for k in fields:
                x,y=value(by[l],k),value(by[r],k)
                if x is not None and y is not None:
                    groups[(path.stem,fam,work,keys,n,which,label,k)].append(x/y)
    for kk,ratios in sorted(groups.items()):
        assert len(ratios)==len({r["rep"] for r in rows})
        yield [*kk,len(ratios),format(statistics.median(ratios),".6f"),format(min(ratios),".6f"),
               format(max(ratios),".6f"),sum(v>1 for v in ratios),sum(v<1 for v in ratios)]
if __name__=="__main__":
    w=csv.writer(sys.stdout,lineterminator="\n")
    w.writerow(["panel","family","work","keys","n","arm","contrast","metric","pairs","median","min","max","above1","below1"])
    for p in sys.argv[1:]:
        w.writerows(summarize(Path(p)))
