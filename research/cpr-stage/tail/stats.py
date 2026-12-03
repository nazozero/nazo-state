import json,statistics as st
from pathlib import Path
from collections import defaultdict
r=Path(__file__).resolve().parent
hosts=('0js','78t','bad')
m=st.median
def read(prefix):return [json.loads(line) for h in hosts for line in (r/f'{prefix}-{h}.jsonl').read_text().splitlines()]
def save(file,rows):(r/file).write_text('\n'.join('|'+'|'.join(map(str,row))+'|' for row in rows)+'\n',encoding='utf8')
a=read('attribution')
assert len({(x['host'],x['rep'],x['arm']) for x in a})==len(a)==18
dw=[['arm','term','median % of top API time','range %','median ops with overlap out of 66'],['---']*5]
for arm in ['clean','align']:
 for t in ['direct','saver','same','cross']:
  q=[];counts=[]
  for x in a:
   if x['arm']!=arm:continue
   f=x['top'];assert len(f)==66 and not any(x['dropped'])
   q.append(100*sum(z[t] for z in f)/sum(z['api'] for z in f));counts.append(sum(z[t]>0 for z in f))
  dw.append([arm,t,f'{m(q):.2f}',f'{min(q):.2f}–{max(q):.2f}',m(counts)])
save('WAIT.md',dw)
import sys
if '--wait-only' in sys.argv:sys.exit(0)
data=read('times');groups=defaultdict(dict)
for x in data:
 k=(x['kind'],x['sh'],x['ws'],x['size'],x['arm'],x['phase']);i=(x['host'],x['rep']);assert i not in groups[k];groups[k][i]=x
assert len(data)==486 and all(len(g)==18 for g in groups.values())
s=[('ops/s','no',1,lambda x:x['ops']*1e9/x['life']),('window ops/s','no',1,lambda x:x['ops']*1e9/x['wall']),('CPU us/op','no',0,lambda x:x['life_cpu']/x['ops']/1000),('P95 us','yes',0,lambda x:x['p95']/1000),('P99 us','yes',0,lambda x:x['p99']/1000),('P99.9 us','yes',0,lambda x:x['p999']/1000),('save ms','no',0,lambda x:m(x['saves'])/1e6),('reopen ms','no',0,lambda x:x['reopen']/1e6),('peak MiB','no',0,lambda x:x['peak']/1024),('PSS MiB','no',0,lambda x:x['pss']/1024)]
p=[('e2e write P99 ms','yes',0,lambda x:x['writes']['queue_api_p99_ns']/1e6),('API write P99 us','yes',0,lambda x:x['writes']['api_p99_ns']/1e3),('API write P99.9 us','yes',0,lambda x:x['writes']['api_p999_ns']/1e3),('max write ms','yes',0,lambda x:x['writes']['api_max_ns']/1e6),('e2e read P99 ms','yes',0,lambda x:x['reads']['queue_api_p99_ns']/1e6),('save ms','yes',0,lambda x:m(x['saves_ms'])),('CPU us/op','yes',0,lambda x:x['cpu_ns']/(x['writes']['count']+x['reads']['count'])/1000),('peak MiB','yes',0,lambda x:x['peak_kib']/1024)]
pairs=[['kind','shards/keys/bytes','metric','align vs','paired median','wins/18','min','max'],['---']*8]
for kind,metrics in [('saturated',s),('paced',p)]:
 rows=[['shards/keys/bytes','arm']+[a[0] for a in metrics],['---']*(2+len(metrics))]
 for case in sorted({k[1:4] for k in groups if k[0]==kind}):
  label='/'.join(map(str,case))
  for arm in ['clean','align','kevy']:
   vals=[m(f(x) for x in groups[kind,*case,arm,phase].values()) for _,phase,up,f in metrics]
   rows.append([label,arm]+[f'{v:,.0f}' if 'ops/s' in metrics[i][0] else f'{v:.3f}' for i,v in enumerate(vals)])
  for name,phase,up,f in metrics:
   a=groups[kind,*case,'align',phase]
   for arm in ['clean','kevy']:
    b=groups[kind,*case,arm,phase];z=[f(a[i])/f(b[i]) for i in a];pairs.append([kind,label,name,arm,f'{m(z):.4f}',sum(v>1 if up else v<1 for v in z),f'{min(z):.4f}',f'{max(z):.4f}'])
 save(kind.upper()+'.md',rows)
save('PAIRS.md',pairs)

