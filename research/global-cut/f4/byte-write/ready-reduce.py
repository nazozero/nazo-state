from pathlib import Path
import itertools, csv, json, statistics, sys, zipfile
p=Path(__file__).resolve().parent
med=statistics.median
name=sys.argv[1] if len(sys.argv)>1 else "ready"
assert name in ("ready","single","sync","direct")
with zipfile.ZipFile(p/(name+"-rounds.zip")) as z:
    rows=[json.loads(line) for f in z.namelist() for line in z.read(f).splitlines()]
assert len(rows)==(72 if name=="sync" else 288 if name=="direct" else 144) and all(v["returncode"]==0 for v in rows)
with (p/(name+"-comparison.csv")).open("w",newline="") as f:
    out=csv.writer(f)
    out.writerow("size threads arm ops_s cpu_us_op p99_us p999_us paired_over_batch_median paired_over_kevy_median wins_over_kevy pairs".split())
    for size,threads in sorted({(r["size"],r["threads"]) for r in rows}):
        data={}
        for arm in ("batch","ready","kevy"):
            runs=[v for v in rows if (v["size"],v["arm"])==(size,arm) and v["threads"]==threads]
            data[arm]={(r["host"],r["pair"]):r["metrics"]["operations"]*1e9/r["metrics"]["wall_ns"] for r in runs if not r["timed"]}
            assert len(data[arm])==12
        for arm,g in data.items():
            runs=[v for v in rows if (v["arm"],v["size"])==(arm,size) and v["threads"]==threads]
            c=med(v["metrics"]["cpu_ns"]/1000/v["metrics"]["operations"] for v in runs if not v["timed"])
            t=[v["metrics"] for v in runs if v["timed"]]
            wins=sum(v>data["kevy"][k] for k,v in g.items())
            out.writerow([size,threads,arm,round(med(g.values()),2),round(c,4),round(med(v["all_p99_ns"]/1000 for v in t),2),(round(med(v["all_p999_ns"]/1000 for v in t),2) if name!="sync" else ""),round(med(v/data["batch"][k] for k,v in g.items()),4),round(med(v/data["kevy"][k] for k,v in g.items()),4),wins,len(g)])
