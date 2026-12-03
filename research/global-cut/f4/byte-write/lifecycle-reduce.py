import csv,json,statistics,zipfile
from pathlib import Path
p=Path(__file__).resolve().parent
with zipfile.ZipFile(p/"lifecycle-rounds.zip") as z:
    rows=[json.loads(line) for f in z.namelist() for line in z.read(f).splitlines()]
assert len(rows)==162 and all(x["returncode"]==0 for x in rows)
with (p/"lifecycle-table.csv").open("w",newline="") as f:
    w=csv.writer(f)
    w.writerow("shape work arm ops_s cpu_ns_op p99_ns p999_ns paired_over_kevy wins_over_kevy paired_over_baseline pairs".split())
    for shape,work in sorted({(x["shape"],x["work"]) for x in rows}):
        per={}; m=statistics.median
        for a in ("baseline","selected","kevy"):
            per[a]={(x["host"],x["pair"]):x["metrics"]["ops_s"] for x in rows if (x["arm"],x["shape"],x["timed"])==(a,shape,False)}
            assert len(per[a])==9
        for a,g in per.items():
            rs=[x for x in rows if x["arm"]==a and x["shape"]==shape]
            def med(key,t):
                values=[x["metrics"][key] for x in rs if x["timed"]==t and x["metrics"].get(key) is not None]
                return round(m(values),3) if len(values)==len(g) else ""
            ratios=[v/per["kevy"][k] for k,v in g.items()]
            w.writerow([shape,work,a,round(m(g.values()),1),med("cpu_ns_op",False),med("p99_ns",True),med("p999_ns",True),
                        round(m(ratios),4),sum(x>1 for x in ratios),round(m(v/per["baseline"][k] for k,v in g.items()),4),len(g)])
