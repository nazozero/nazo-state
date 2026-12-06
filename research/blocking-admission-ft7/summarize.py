import csv, gzip, json, statistics
from pathlib import Path
p=Path(__file__).resolve().parent
ds=[json.loads(line) for line in gzip.open(p/'rounds.jsonl.gz','rt')]
assert len(ds)==72
ms=statistics.median
out=[]
for x in ds:
 assert len(x['raw_ns'])==x['ops']==256*x['workers']
 out.append({'bytes':x['width'],'connections':x['workers'],'keys':'same' if x['shared'] else 'independent','round':x['round']+1,'version':{'base':'b356de45','control':'44325f29','lean-on':'candidate'}[x['arm']],'ops/s':x['ops']*1e9/x['wall_ns'],'P99_ms':x['quant_ns'][2]/1e6,'server_us/op':x['server_cpu_ns']/x['ops']/1e3,'PSS_MiB':x['pss_kib']/1024,'client_us/op':x['client_cpu_ns']/x['ops']/1e3})
with open(p/'rounds.csv','w',newline='') as f:
 w=csv.DictWriter(f,out[0],lineterminator='\n');w.writeheader();w.writerows(out)
pairs=[];summary=[]
for cell in dict.fromkeys((v['bytes'],v['connections'],v['keys']) for v in out):
 case=[v for v in out if (v['bytes'],v['connections'],v['keys'])==cell]
 for metric in list(out[0])[5:]:
  rows=[]
  for r in range(1,7):
   a={v['version']:v[metric] for v in case if v['round']==r}
   rows.append(dict(size=cell[0],clients=cell[1],keys=cell[2],metric=metric,round=r,**a,vs_main=a['candidate']/a['b356de45'],vs_old=a['candidate']/a['44325f29']))
  pairs+=rows
  v={k:ms(x[k] for x in rows) for k in ('b356de45','candidate','44325f29','vs_main','vs_old')}
  summary.append(dict(size=cell[0],clients=cell[1],keys=cell[2],metric=metric,**v))
for name,data in [('pairs.csv',pairs),('summary.csv',summary)]:
 with open(p/name,'w',newline='') as f:
  w=csv.DictWriter(f,data[0],lineterminator='\n');w.writeheader();w.writerows(data)
