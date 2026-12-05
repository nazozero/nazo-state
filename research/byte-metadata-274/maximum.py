from pathlib import Path
from statistics import median
import gzip,json,sys,csv
root=Path(__file__).parent/sys.argv[1]
pairs={}
for f in (root/'raw').glob('*-tcp*.gz'):
 for line in gzip.open(f,'rt'):
  x=json.loads(line)
  if x['cmd']!='EXISTS' or x['profile']!='4K-pipeline':continue
  assert x['samples']==256
  wall=x['ops']*1e6/x['qps']
  pairs.setdefault((x['host'],x['r']),{})[x['arm']]=dict(wall_us=wall,p50_us=x['p50_us'],sample_max_us=x['sample_p999_us'],sample_p99_us=x['sample_p99_us'],server_cpu_us=x['server_cpu_us'],client_cpu_us=x['client_cpu_us'])
rows=[]
for (h,r),v in sorted(pairs.items()):
 b,n=v['base'],v['new']; rows.append(dict(host=h,round=r,**{'base_'+k:a for k,a in b.items()},**{'new_'+k:a for k,a in n.items()}))
with (root/'exists-pipeline-max.csv').open('w',newline='') as f:
 w=csv.DictWriter(f,rows[0].keys(),lineterminator='\n');w.writeheader();w.writerows(rows)
for key in b:
 print(key, round(median(x['base_'+key] for x in rows),3),round(median(x['new_'+key] for x in rows),3), round(median(x['new_'+key]/x['base_'+key] for x in rows),4))
print(len(rows),'pairs; sample max is a maximum over 256 batches, not a population percentile')

