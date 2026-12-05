import csv,json,glob,statistics as st,sys
from collections import defaultdict,Counter
arm=sys.argv[1];data=defaultdict(dict)
for f in glob.glob('*-278-formal-'+arm+'.jsonl'):
 for line in open(f):
  x=json.loads(line);data[x['profile'],x['cmd'],x['host'],x['r']][x['arm']]=x
def dump(f,rows):
 with open(f,'w',newline='',encoding='utf-8-sig') as fh:
  w=csv.DictWriter(fh,list(dict.fromkeys(k for r in rows for k in r)));w.writeheader();w.writerows(rows)
groups=defaultdict(list);rows=[];metrics=['qps','server_cpu_us','client_cpu_us','p50_us','p95_us','p99_us','server_pss_mib']
for (p,c,h,r),d in data.items():
 assert len(d)==3
 row=dict(profile=p,cmd=c,host=h,round=r,seed=d['main']['seed'])
 for a,x in d.items():
  row[a+'_status']=x['status']
  if x['status']!='OK':
   row[a+'_error']=x['error'];continue
  for k in metrics:row[a+'_'+k]=x.get(k)
 for a in ['main','Kevy']:
  if d[a]['status']=='OK' and d['candidate']['status']=='OK':row['ratio_'+a]=d['candidate']['qps']/d[a]['qps']
 rows.append(row)
 for loc in [h,'both']:groups[p,c,loc].append(row)
dump('pairs-'+arm+'.csv',rows)
summary=[]
for (p,c,h),xs in groups.items():
 assert len(xs)==(12 if h=='both' else 6)
 row=dict(profile=p,cmd=c,host=h,rounds=len(xs))
 for field in xs[0]:
  if any(field.endswith(k) for k in metrics) or field.startswith('ratio_'):
   vs=[v.get(field) for v in xs];row[field]=st.median(vs) if all(q is not None for q in vs) else None
 summary.append(row)
 if h=='both':print(p,c,*[round(row[k],3) if row.get(k) else '-' for k in ['main_qps','candidate_qps','Kevy_qps','ratio_main','ratio_Kevy']])
dump('absolute-'+arm+'.csv',summary)
print(Counter((z['arm'],z['cmd'],z['status']) for d in data.values() for z in d.values() if z['status']!='OK'))
