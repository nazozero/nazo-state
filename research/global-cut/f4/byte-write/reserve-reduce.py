from pathlib import Path
import csv, itertools, json, statistics, zipfile
p=Path(__file__).resolve().parent
with zipfile.ZipFile(p/"reserve-rounds.zip") as z:
    rows=[json.loads(line) for f in z.namelist() for line in z.read(f).splitlines()]
assert len(rows)==480 and all(x["returncode"]==0 for x in rows)
arms=("ready","ready-reserve","direct","direct-reserve","kevy")
with (p/"reserve-table.csv").open("w",newline="") as f:
    out=csv.writer(f)
    out.writerow("size writers arm ops_s cpu_us_op p95_us p99_us p999_us paired_over_kevy wins_over_kevy paired_over_same_admission_unreserved n".split())
    for size,writers in itertools.product((64,4096),(1,4)):
        data={}
        for a in arms:
            rs=[x for x in rows if (x["size"],x["threads"],x["timed"],x["arm"])==(size,writers,False,a)]
            data[a]={(x["host"],x["pair"]):x["metrics"]["operations"]*1e9/x["metrics"]["wall_ns"] for x in rs}
            assert len(data[a])==12
        for a in arms:
            g=data[a]; rs=[x for x in rows if (x["size"],x["threads"],x["arm"])==(size,writers,a)]
            m=statistics.median
            cpu=m(x["metrics"]["cpu_ns"]/1000/x["metrics"]["operations"] for x in rs if not x["timed"])
            tail=lambda key:round(m(x["metrics"][key]/1000 for x in rs if x["timed"]),3)
            ref=a.removesuffix("-reserve")
            out.writerow([size,writers,a,round(m(g.values()),2),round(cpu,4),tail("all_p95_ns"),tail("all_p99_ns"),tail("all_p999_ns"),round(m(v/data["kevy"][k] for k,v in g.items()),5),sum(v>data["kevy"][k] for k,v in g.items()),round(m(v/data[ref][k] for k,v in g.items()),5),len(g)])
