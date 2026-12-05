from pathlib import Path
from collections import defaultdict
from statistics import median as md
import csv,json,sys
p=Path(__file__).parent;panel=sys.argv[1] if len(sys.argv)>1 else 'confirm';g=defaultdict(dict)
for host in ('gb1','bfk'):
 source=p/f'{host}-{panel}.jsonl'
 if not source.is_file():source=p/'receipts'/source.name
 for l in source.read_text().splitlines():
  z=json.loads(l);assert 'error' not in z,z
  k=(z['n'],z['w'],z['cmd'],z['dist']);key=(host,z['r'],z['arm']);assert key not in g[k]
  g[k][key]=z['m']
fields={'ops_s':1,'cpu_ns_op':1000,'p95_ns':1e6,'p99_ns':1e6,'p999_ns':1e6,'pss_kib':1024,'rss_kib':1024,'reopen_us':1000,'final_barrier_us':1000}
cols=['ops_s','cpu_us_op','p95_ms','p99_ms','p999_ms','pss_mib','rss_mib','reopen_ms','fence_ms']
arms=['base','new','kevy'];out=[];pairs=[]
for k,v in g.items():
 row=dict(n=k[0],width=k[1],contract=k[2],dist=k[3]);summ=row.copy()
 for a in arms:
  for (field,scale),col in zip(fields.items(),cols):
   ms=[m[field]/scale for (h,r,arm),m in v.items() if arm==a and m[field]!=None];summ[a+'_'+col]=md(ms) if ms else None
 for h in ('gb1','bfk'):
  for r in range(6):
   vr=[v[h,r,a] for a in arms];raw=row|dict(host=h,round=r+1)
   for (field,scale),col in zip(fields.items(),cols):
    for a,m in zip(arms,vr):raw[a+'_'+col]=None if m[field]==None else m[field]/scale
   for a in ['base','kevy']:
    for col in cols:
     raw['vs_'+a+'_'+col]=None if raw[a+'_'+col] in (None,0) else raw['new_'+col]/raw[a+'_'+col]
   pairs.append(raw)
 rs=pairs[-12:]
 for a in ['base','kevy']:
  for col in cols:
   xs=[r['vs_'+a+'_'+col] for r in rs if r['vs_'+a+'_'+col]!=None];summ['vs_'+a+'_'+col]=md(xs) if xs else None
  summ['wins_'+a]=sum(r['vs_'+a+'_ops_s']>1 for r in rs)
 out.append(summ);print(k,' base/new/kevy',*[round(summ[a+'_ops_s']) for a in arms], ' CPU/throughput/p99/reopen paired',*[round(summ['vs_base_'+j] or 0,3) for j in ['cpu_us_op','ops_s','p99_ms','reopen_ms']], 'wins',summ['wins_base'])
for f,rows in [('absolute',out),('pairs',pairs)]:
 with (p/f'{panel}-{f}.csv').open('w',newline='')as t:
  wr=csv.DictWriter(t,list(rows[0]));wr.writeheader();wr.writerows(rows)
