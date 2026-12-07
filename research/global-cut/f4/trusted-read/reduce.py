from pathlib import Path
import csv, itertools, json, statistics, zipfile
p=Path(__file__).resolve().parent
with zipfile.ZipFile(p/"rounds.zip") as z:
    rows=[json.loads(line) for f in z.namelist() for line in z.read(f).splitlines()]
assert len(rows)==192 and all(r["returncode"]==0 for r in rows)
with (p/"comparison.csv").open("w",newline="") as f:
    out=csv.writer(f)
    out.writerow("threads bytes keys metric nazo kevy paired_median higher n".split())
    for threads,size,keys in itertools.product((1,4),(64,4096),(256,4096)):
        for metric, timed in (("ops_s",False),("cpu_ns_op",False),("p99_ns",True),("p999_ns",True)):
            d={}
            for arm in ("nazo","kevy"):
                d[arm]={(r["host"],r["pair"]):r["metrics"][metric] for r in rows if (r["writers"],r["size"],r["keys"],r["arm"],r["timed"])==(threads,size,keys,arm,timed)}
                assert len(d[arm])==6
            ratios=[a/d["kevy"][k] for k,a in d["nazo"].items()]
            out.writerow([threads,size,keys,metric,round(statistics.median(d["nazo"].values()),3),round(statistics.median(d["kevy"].values()),3),round(statistics.median(ratios),4),sum(x>1 for x in ratios),len(ratios)])
