"""Recompute per-run resource and rate fields, then medians across repeats in exactly one cell."""
import argparse
import csv
import json
import statistics
from collections import defaultdict
from pathlib import Path

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--study",type=Path,default=Path(__file__).resolve().parents[1])
    p.add_argument("--plot",action="store_true")
    args=p.parse_args()
    data=args.study/"evidence"
    groups=defaultdict(list)
    for which in ("one","four","long"):
        for line in (data/f"curves-{which}.jsonl").read_text().splitlines():
            r=json.loads(line)
            n=r["jobs"]
            paced=r["rate"]>0
            assert all(r[field]["n"]==n for field in ("api","e2e","generator","pre_api"))
            assert r["oracle_keys"]==(0 if r["engine"]=="noop" else r["keys"])
            assert r["verified_reopen"]==(r["mode"]=="sync")
            assert 0<=r["within"]<=n
            row={"drain_tp":n*1e9/max(r["request_wall_ns"],r["schedule_ns"]),
                 "cutoff_pct":100*r["within"]/n if paced else None,
                 "drain_ms":max(0,r["request_wall_ns"]-r["schedule_ns"])/1e6 if paced else None,
                 "cpu_ns_op":r["cpu_ns"]/n, "rss_end_kib":r["after"]["rss_kib"],"pss_end_kib":r["after"]["pss_kib"]}
            for timing in ["api","pre_api","e2e","generator"]:
                for q in ["p95_ns","p99_ns","p999_ns"]:
                    val=r[timing][q]
                    row[timing+"_"+q]=val if paced or timing in ("api","generator") else None
            groups[r["profile"],n,r["load"],r["rate"],r["engine"]].append(row)
    result=[]
    for (profile,n,load,rate,engine),rs in groups.items():
        fields={k:statistics.median(s[k] for s in rs) if rs[0][k] is not None else None for k in rs[0]}
        result.append(dict(profile=profile,jobs=n,load=load,offered_s=rate,engine=engine,repetitions=len(rs),**fields))
    result.sort(key=lambda r:(r["profile"],r["jobs"],r["offered_s"],r["engine"]))
    with (data/"curve-summary.csv").open("w") as f:
        w=csv.DictWriter(f,fieldnames=result[0]);w.writeheader();w.writerows(result)
    if not args.plot:return
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    fig,axes=plt.subplots(2,2,figsize=(10,6.1),layout="constrained")
    for j,(profile,n,scale,title) in enumerate([
        ("four-uniform-80-20",131072,1e6,"Memory · 80% reads / 20% atomic increments"),
        ("four-sync-incr",640,1e3,"Synchronous persistence · 100% atomic increments")]):
        for engine,color in [("nazo","#046c70"),("kevy","#a44614"),("noop","#718096")]:
            rs=[r for r in result if r["profile"]==profile and r["engine"]==engine and r["jobs"]==n and r["offered_s"]]
            if not rs: continue
            for i,field in enumerate(["drain_tp","e2e_p99_ns"]):
                ax=axes[i,j]
                ax.plot([r["offered_s"]/scale for r in rs],
                       [r[field]/(scale if i==0 else 1e6) for r in rs],marker="o",lw=2,c=color,
                       ls=":" if engine=="noop" else "-",label={"nazo":"Nazo-State","kevy":"Kevy Embedded","noop":"No-op driver"}[engine])
                ax.grid(True,alpha=.2)
        unit="million" if j==0 else "thousand"
        axes[0,j].set_title(title,fontsize=10.5,loc="left")
        axes[0,j].set_ylabel(f"Drained throughput ({unit}/s)")
        axes[1,j].set_ylabel("Scheduled response P99 (ms)")
        axes[1,j].set_yscale("log")
        axes[1,j].set_xlabel(f"Offered rate ({unit} requests/s)")
        axes[0,j].legend(fontsize=8)
    fig.suptitle("Four callers on a shared guest  |  medians of three finite runs per point",fontsize=14)
    with plt.rc_context({"svg.fonttype":"none","svg.hashsalt":"u13"}):
        fig.savefig(data/"load-curves.svg",metadata={"Date":None})
if __name__=="__main__":main()
