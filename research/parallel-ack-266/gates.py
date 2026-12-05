import csv,json,sys,statistics as s,collections
from pathlib import Path
p=Path(__file__).parent
mode=sys.argv[1]
a=list(csv.DictReader((p/(mode+'-absolute.csv')).open()));pairs=list(csv.DictReader((p/(mode+'-pairs.csv')).open()))
breaches=[]
for x in a:
 k=(x['n'],x['width'],x['contract'],x['dist'])
 for m,kind,bound in [('ops_s','min',.95),('cpu_us_op','max',1.05),('rss_mib','max',1.05),('pss_mib','max',1.05)]+([('p95_ms','max',1.10),('p99_ms','max',1.10)] if x['contract']=='ack' else []):
  v=float(x['vs_base_'+m])
  if (kind=='min' and v<bound) or (kind=='max' and v>bound):breaches.append(dict(cell=k,metric=m,paired=v,bound=bound))
 if k==('4','16384','ack','independent'):
  for other in ('base','kevy'):
   v=float(x['vs_'+other+'_ops_s'])
   if v<=1:breaches.append(dict(cell=k,metric='throughput vs '+other,paired=v,bound=1))
print(json.dumps(breaches));(p/(mode+'-gates.json')).write_text(json.dumps(breaches,indent=2))
small=[r for r in pairs if (r['n'],r['width'],r['contract'],r['dist'])==('4','16384','ack','independent')]
for h in ('gb1','bfk'):
 z=[r for r in small if r['host']==h];print(h,[(c,round(s.median(float(r[c+'_ops_s']) for r in z)),round(s.median(float(r[c+'_p99_ms']) for r in z),2)) for c in ('base','new','kevy')],sum(float(r['new_ops_s'])>float(r['kevy_ops_s']) for r in z))
