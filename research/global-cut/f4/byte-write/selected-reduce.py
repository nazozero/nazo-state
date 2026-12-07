from pathlib import Path
import csv,json,statistics,sys,zipfile
p=Path(__file__).resolve().parent
domains = sys.argv[1:] == ["domains"]
label = "domains" if domains else "selected"
with zipfile.ZipFile(p/(label+"-rounds.zip")) as z:
    rows=[json.loads(line) for f in z.namelist() for line in z.read(f).splitlines()]
assert len(rows)==(72 if domains else 90) and all(v["returncode"]==0 for v in rows)
with (p/(label+"-table.csv")).open("w",newline="") as f:
    w=csv.writer(f)
    w.writerow("work arm ops_s cpu_us_op p95_us p99_us hot_hwm_mib hot_final_pss_mib read_ops write_ops paired_over_reference wins pairs".split())
    for case,ref in ([("domains","domain-kevy")] if domains else [("strong","sync-kevy"),("maintenance","base-maintain")]):
        by={};timed={};rates={}
        for arm in sorted({v["arm"] for v in rows if v["work"]==case}):
            allrows=[x for x in rows if x["arm"]==arm]
            by[arm]=[x["metrics"] for x in allrows if not x["timed"]]
            timed[arm]=[x["metrics"] for x in allrows if x["timed"]]
            rates[arm]={(x["host"],x["pair"]):x["metrics"]["operations"]*1e9/x["metrics"]["wall_ns"] for x in allrows if not x["timed"]}
        for arm,g in rates.items():
            m=statistics.median
            def estimate(key,div=1):return round(m(v[key]/div for v in by[arm]),3) if key in by[arm][0] else ""
            assert len(g)==9
            rr=[v/rates[ref][k] for k,v in g.items()]
            w.writerow([case,arm,round(m(g.values()),2),round(m(v["cpu_ns"]/v["operations"]/1000 for v in by[arm]),3),
                        round(m(v["all_p95_ns"]/1000 for v in timed[arm]),2),round(m(v["all_p99_ns"]/1000 for v in timed[arm]),2),
                        estimate("hot_hwm_kib",1024),estimate("hot_final_pss_kib",1024),estimate("read_ops"),estimate("write_ops"),round(m(rr),4),sum(v>1 for v in rr),len(rr)])
