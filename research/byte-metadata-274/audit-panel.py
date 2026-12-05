from pathlib import Path
from collections import defaultdict
import csv,gzip,json,sys,statistics
root=Path(__file__).resolve().parent/sys.argv[1]
rows=list(csv.DictReader((root/'absolute.csv').open()))
ps=list(csv.DictReader((root/'pairs.csv').open()))
assert len(ps)==8408
failures=[]
for p in ps:
 assert p['new_status']==p['base_status']=='OK'
key=lambda x:tuple(x[k] for k in ('panel','profile','cmd','width','n','cores','space','pipe'))
lookup=defaultdict(list)
for p in ps: lookup[key(p)].append(p)
for r in rows:
 a=lookup[key(r)]
 assert len(a)==int(r['pairs'])
 if not r['ratio_qps']: continue
 candidate=[float(v['new_qps']) for v in a];base=[float(v['base_qps']) for v in a]
 assert all(x>0 for x in candidate+base)
 ratio=statistics.median(b/a for a,b in zip(base,candidate))
 assert abs(ratio-float(r['ratio_qps']))<1e-12
 if r['cmd']!='PERSIST' and len(a)>=5 and ratio<.95:
  failures.append(r)
out={'cases':len(rows),'pairs':len(ps),'eligible':sum(r['cmd']!='PERSIST' and int(r['pairs'])>=5 and bool(r['ratio_qps']) for r in rows),'failures':[{k:r[k] for k in ('panel','profile','cmd','width','n','base_qps','new_qps','ratio_qps','wins','pairs')} for r in failures]}
out['pss_mib']={r['width']:[float(r[k]) for k in ('base_server_pss_mib','new_server_pss_mib')] for r in rows if r['panel']=='size'}
out['persist']=[{k:r[k] for k in ('panel','profile','n','width','base_qps','new_qps','ratio_qps')} for r in rows if r['cmd']=='PERSIST' and r['ratio_qps'] and float(r['ratio_qps'])<.95]
out['worst_median_cpu_ratio']={}
for k in ('cpu_us','server_cpu_us','client_cpu_us','p99_us'):
 pick=[r for r in rows if int(r['pairs'])>=5 and r.get('ratio_'+k) and r.get('base_'+k) and float(r['base_'+k])>0]
 row=max(pick,key=lambda x:float(x['ratio_'+k]))
 out['worst_median_cpu_ratio'][k]={j:row[j] for j in ('panel','profile','cmd','width','n','pairs','base_'+k,'new_'+k,'ratio_'+k)}
(root/'review.json').write_text(json.dumps(out,indent=2)+'\n')
print('Reviewed',out['pairs'],'pairs;',len(failures),'below floor; memory',out['pss_mib'])
