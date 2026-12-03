import csv,json,sys
from pathlib import Path
from collections import defaultdict
from statistics import median
p=Path(__file__).resolve().parent
def cells(name,count,key):
 c=defaultdict(dict)
 for h in ("0js","78t","bad"):
    rows=[json.loads(l) for l in (p/f"{h}-{name}.jsonl").read_text().splitlines()]
    assert len(rows)==count
    for r in rows:
        assert not r["rc"];c[tuple(r[k] for k in key)][h,r["r"]]=r["m"]
 return c
def comp(c,ref,metric):
    x=[metric(v)/metric(ref[i]) for i,v in c.items()]
    return [round(median(x),4),sum(i>1 for i in x)]
def m(c,key):
    vs=[r[key] for r in c.values() if r.get(key) is not None]
    return round(median(vs),3) if vs else ""
def save(name,header,rows):
    with (p/(name+".csv")).open("w",newline="") as f:
        w=csv.writer(f);w.writerow(header.split(","));w.writerows(rows)
c=cells("hash",72,("n","s","a"))
rows=[]
for (n,s,a),v in sorted(c.items()):
 rows.append([n,s,a,m(v,"ops_s"),m(v,"cpu_ns_op"),*comp(v,c[n,s,"nazo"],lambda r:r["ops_s"]),*comp(v,c[n,s,"kevy"],lambda r:r["ops_s"])])
save("hash","threads,shards,arm,ops_s,cpu_ns,vs_ref,ref_wins,vs_kevy,kevy_wins",rows)
c=cells("alloc",256,("work","s","t","e","a","timed"))
rows=[]
for (w,s,n,e,a,t),v in sorted(c.items()):
 if t:continue
 tcell=c[w,s,n,e,a,True]
 rows.append([w,s,n,e,a,m(v,"ops_s"),m(v,"cpu_ns_op"),m(v,"rss_kib"),m(v,"pss_kib"),m(tcell,"p95_ns"),m(tcell,"p99_ns"),m(tcell,"p999_ns"),
     *comp(v,c[w,s,n,e,"sys",False],lambda r:r["ops_s"]),*comp(v,c[w,s,n,"kevy",a,False],lambda r:r["ops_s"])])
save("holdout","work,shards,threads,engine,alloc,ops_s,cpu_ns,rss_kib,pss_kib,p95_ns,p99_ns,p999_ns,vs_sys,sys_wins,vs_kevy,kevy_wins",rows)
if (p/"bad-cycles.jsonl").exists():
 c=cells("cycles",24,("e","a"));rows=[]
 for (e,a),v in sorted(c.items()):
    def metric(r):return r["ops"]*1e9/r["take_ns"]
    def life(r):return r["ops"]*1e9/r["life_ns"]
    rows.append([e,a,round(median(metric(r) for r in v.values())),m(v,"life_ns"),m(v,"peak_sample_rss"),
        m(v,"after_drop_rss"),m(v,"after_drop_pss"),*comp(v,c["kevy",a],metric),*comp(v,c["kevy",a],life)])
 save("cycles","engine,alloc,ops_s,life_ns,peak_kib,after_drop_rss_kib,after_drop_pss_kib,vs_kevy,kevy_wins,life_vs_kevy,life_wins",rows)
