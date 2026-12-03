import csv, itertools, json, statistics, sys, zipfile
from pathlib import Path
p=Path(__file__).resolve().parent
arms=("original","generic","bulk","kevy")
prefix = "batch-" if sys.argv[1:] == ["batch"] else ""
with zipfile.ZipFile(p/(prefix+"rounds.zip")) as z:
    data=[json.loads(line) for filename in sorted(z.namelist()) for line in z.read(filename).splitlines()]
assert len(data)==384 and all(x["returncode"]==0 for x in data)
med=statistics.median
with (p/(prefix+"absolute.csv")).open("w",newline="") as f, (p/(prefix+"pairs.csv")).open("w",newline="") as g:
    out,paired=csv.writer(f),csv.writer(g)
    out.writerow(["bytes","writers","arm","pairs","ops_s","cpu_us_op","p99_us","p999_us"])
    paired.writerow(["bytes","writers","baseline","pairs","bulk_over_base_median","bulk_over_base_min","bulk_over_base_max","bulk_wins"])
    for size,workers in itertools.product((64,4096),(1,4)):
        groups={}
        for arm in arms:
            rs=[x for x in data if (x["arm"],x["size"],x["threads"])==(arm,size,workers)]
            untimed=[x for x in rs if not x["timed"]]
            timed=[x["metrics"] for x in rs if x["timed"]]
            groups[arm]={(x["host"],x["pair"]):x["metrics"]["operations"]*1e9/x["metrics"]["wall_ns"] for x in untimed}
            assert len(timed)==len(groups[arm])==12
            out.writerow([size,workers,arm,12,round(med(groups[arm].values()),3),
                          round(med(x["metrics"]["cpu_ns"]/1000/x["metrics"]["operations"] for x in untimed),4),
                          round(med(x["all_p99_ns"]/1000 for x in timed),3),round(med(x["all_p999_ns"]/1000 for x in timed),3)])
        for base in ("original","generic","kevy"):
            ratios=[v/groups[base][k] for k,v in groups["bulk"].items()]
            paired.writerow([size,workers,base,len(ratios),round(med(ratios),5),round(min(ratios),5),round(max(ratios),5),sum(v>1 for v in ratios)])
