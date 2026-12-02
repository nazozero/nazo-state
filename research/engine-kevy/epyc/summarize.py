"""Paired summaries from aggregate receipts; retain all rounds and observer separation."""
import csv,gzip,json,statistics as st
from pathlib import Path
here=Path(__file__).resolve().parent
def rows(path):
    p=path/"rounds.jsonl";z=p.with_suffix(".jsonl.gz")
    with (p.open() if p.exists() else gzip.open(z,"rt")) as f:return list(map(json.loads,f))
def write(path, records):
    with (path/"paired.csv").open("w",newline="") as stream:
        csv.writer(stream,lineterminator="\n").writerows([["cell","numerator","denominator","metric","median_numerator","median_denominator","paired_median","wins","pairs","min","max"],*records])
def add(store,c,a,b,m,num,den,hi=False):
    assert len(num)==len(den) and len(num)>1 and all(n is not None for n in num+den)
    r=[n/d for n,d in zip(num,den)]
    store.append([c,a,b,m,st.median(num),st.median(den),st.median(r),sum(x>1 if hi else x<1 for x in r),len(r),min(r),max(r)])
def native(path,arms):
    data=rows(path);out=[]
    lookup={(tuple(d["case"]), d["arm"], d["observer"],d["repeat"]):d for d in data}
    for cell in dict.fromkeys(k[0] for k in lookup):
        for a,b in arms:
            for m,observer,f in [
                    ("throughput","throughput",lambda x:x["operations_per_second"]),("cpu_ns_op","throughput",lambda x:x["total_cpu_ns_per_operation"]),
                    ("rss_kib","throughput",lambda x:x["client_sampled_peak"]["rss_kib"]),("pss_kib","throughput",lambda x:x["client_sampled_peak"]["pss_kib"]),
                    *[(m,"latency",lambda x,k=m:x["latency"][k]) for m in ("p95_ns","p99_ns","p999_ns")]]:
                add(out,"/".join(map(str,cell)),a,b,m,*[[f(lookup[cell,arm,observer,r]) for r in range(6)] for arm in (a,b)],m=="throughput")
    write(path,out)
def clock(path):
    data={r["id"]:r for r in rows(path)}; out=[]
    for density in (0,1,8):
        for size in (2,64):
            for b in ("parent","static"):
                for m,phase,f in [("throughput","throughput",lambda x:x["n"]*1e9/x["wall_ns"]),("cpu_ns_op","throughput",lambda x:x["cpu_ns"]/x["n"]),
                       *[(k,"throughput",lambda x,i=i:x["rss_pss_kib"][i]) for i,k in enumerate(("rss_kib","pss_kib"))],
                       *[(k,"latency",lambda x,i=i:x["tail_ns"][i]) for i,k in enumerate(("p95_ns","p99_ns","p999_ns"))]]:
                    add(out,f"finite_every={density}/keys={size}","candidate",b,m,*[[f(data[f"{density}-{size}-{r}-{phase}-{arm}"]) for r in range(6)] for arm in ("candidate",b)],m=="throughput")
    write(path,out)
def visit(path):
    data=rows(path);out=[]
    for keys,size in ((65536,64),(8192,4096)):
        for v in ("presence","length","first","ends"):
            for m,phase,f in [("throughput","none",lambda x:x["ops"]*1e9/x["wall_ns"]),("cpu_ns_op","none",lambda x:x["process_ns"]/x["ops"]),
                    ("rss_kib","none",lambda x:x["rss_kib"]),("pss_kib","none",lambda x:x["pss_kib"]),
                    *[(k,"sampled",lambda x,k=k:x[k]) for k in ("p95_ns","p99_ns","p999_ns")]]:
                vals=[]
                for arm in ("nazo","kevy"):
                    ordered=sorted((x for x in data if (x["keys"],x["payload"],x["visit"],x["engine"],x["mode"])==(keys,size,v,arm,phase)),key=lambda x:x["block"])
                    assert len(ordered)==6
                    vals.append([f(x) for x in ordered])
                add(out,f"{keys}/{size}/{v}","nazo","kevy",m,*vals,m=="throughput")
    write(path,out)
if __name__=="__main__":
    native(here/"memory",[("lazy","parent"),("lazy","kevy"),("parent","kevy")])
    native(here.parent/"record-order",[("alt","stock"),("stock","kevy"),("alt","kevy")])
    clock(here/"delete");clock(here.parent/"delete-clock/confirm");visit(here.parent/"value-visit")
