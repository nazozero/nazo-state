import csv,json,statistics,sys
from pathlib import Path
d=Path(__file__).resolve().parent
rows=list(csv.DictReader((d/'results.csv').open()))
groups={}
for r in rows:groups.setdefault((r['engine'],r['mode'],int(r['rep'])),{})[r['layout']]=r
def num(r,k):return float(r[k])
summary=[]
for engine in ('nazo','kevy'):
 for mode in ('untimed','sampled'):
  for layout in ('owned','same','offset'):
   gs=[groups[(engine,mode,i)] for i in range(4)]
   rate=[num(g[layout],'ops_per_sec') for g in gs]
   cpu=[num(g[layout],'cpu_ns_per_op') for g in gs]
   rel=[num(g[layout],'ops_per_sec')/num(g['owned'],'ops_per_sec') for g in gs]
   cr=[num(g[layout],'cpu_ns_per_op')/num(g['owned'],'cpu_ns_per_op') for g in gs]
   row=dict(engine=engine,mode=mode,layout=layout,rate_median=statistics.median(rate),cpu_ns_median=statistics.median(cpu),paired_rate_versus_owned=statistics.median(rel),paired_cpu_versus_owned=statistics.median(cr),paired_min=min(rel),paired_max=max(rel))
   if mode=='sampled':
    for q in ('p95','p99','p999'):
     z=[num(g[layout],'sample_'+q+'_ns') for g in gs]
     row[q+'_ns_median']=statistics.median(z)
   summary.append(row)
with (d/'summary.csv').open('w',newline='') as f:
 cols=list(dict.fromkeys(k for r in summary for k in r))
 w=csv.DictWriter(f,cols);w.writeheader();w.writerows(summary)
assert all(int(r['sample_count'])==int(r['calls'])//16 if r['mode']=='sampled' else int(r['sample_count'])==0 for r in rows)
assert all(json.loads(r['terminal'])==[int(r['calls'])//4]*4 for r in rows)
assert all(int(r['calls'])//4*(int(r['calls'])//4+1)//2==v for r in rows for v in json.loads(r['return_sums']))
assert len(rows)==54 and sum(r['full_return_permutation_verified']=='True' for r in rows)==6
