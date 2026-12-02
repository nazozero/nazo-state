import json,statistics,csv,gzip
from pathlib import Path
here=Path(__file__).resolve().parent
def med(x):return statistics.median(x)
rows=[];comparisons=[]
for path in (here/'evidence').glob('*/rows.jsonl*'):
 if 'network' in str(path):continue
 data=[json.loads(l)for l in (gzip.open(path,'rt')if path.suffix=='.gz'else path.open())]
 assert all(x['exit']==0 for x in data)
 groups={}
 for row in data:groups.setdefault(row['cell'],[]).append(row)
 for ci,group in groups.items():
  arms=sorted({x['arm']for x in group});by={(x['round'],x['mode'],x['arm']):x['result']for x in group};base=group[0]['result'];label=[path.parent.name,base['kind'],base['work'],base['threads'],base['keys'],base['size']]
  for arm in arms:
   speed=[x['result']for x in group if x['arm']==arm and x['mode']=='speed'];tail=[x['result']for x in group if x['arm']==arm and x['mode']=='latency']
   row=dict(zip(['panel','key','work','threads','keys','value_B'],label));row['arm']=arm;row['rounds']=len(speed)
   for m in ['ops_s','cpu_ns_op','rss_kib','pss_kib','build_cpu_ns','build_ns','allocations','allocated_bytes']:row[m]=med([x[m]for x in speed])
   for m in ['p50_ns','p95_ns','p99_ns','p999_ns']:row[m]=med([x[m]for x in tail])if tail else None
   rows.append(row)
  for ref in ['std','kevy']:
   if ref not in arms:continue
   obj=dict(zip(['panel','key','work','threads','keys','value_B'],label));obj['reference']=ref
   for metric,mode in [('ops_s','speed'),('cpu_ns_op','speed'),('p999_ns','latency')]:
    ratios=[by[r,mode,'fold'][metric]/by[r,mode,ref][metric]for r in range(6)if (r,mode,'fold')in by]
    if ratios:obj[metric]={'median':med(ratios),'min':min(ratios),'max':max(ratios),'wins':sum(x>1 if metric=='ops_s'else x<1 for x in ratios),'n':len(ratios)}
   comparisons.append(obj)
(here/'native-summary.json').write_text(json.dumps({'absolute':rows,'paired':comparisons},indent=2)+'\n')
if rows:
 with(here/'NATIVE.csv').open('w',newline='')as f:w=csv.DictWriter(f,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
for x in comparisons:
 if x['reference']=='std':print(x['panel'],x['key'],x['work'],x['threads'],x['keys'],x['value_B'], 'T',round(x['ops_s']['median'],3),'CPU',round(x['cpu_ns_op']['median'],3),'P999',round(x.get('p999_ns',{}).get('median',0),3),'wins',x['ops_s']['wins'])
