import json,statistics,csv
from pathlib import Path
p=Path(__file__).resolve().parent;data=[json.loads(l)for l in(p/'evidence/hash96-network-b/rows.jsonl').read_text().splitlines()];assert len(data)==144 and all(x['exit']==0 for x in data)
median=statistics.median;absolute=[];paired=[]
for ci in sorted({x['cell']for x in data}):
 g=[x for x in data if x['cell']==ci];by={(x['round'],x['mode'],x['arm']):x['result']for x in g}
 b=g[0]['result'];label={k:b[k]for k in ['work','threads','keys','bytes']}
 for arm in ['std','fold']:
  rate=[x['result']for x in g if x['arm']==arm and x['mode']=='speed'];tail=[x['result']for x in g if x['arm']==arm and x['mode']=='latency']
  r=label|{'arm':arm,'command_s':median(x['operations']*x['keys_per_op']*1e9/x['wall_ns']for x in rate),'cpu_ns_command':median(x['cpu_ns']/(x['operations']*x['keys_per_op'])for x in rate),'server_cpu_ns_command':median(x['server_cpu_ns']/(x['operations']*x['keys_per_op'])for x in rate),'client_cpu_ns_command':median(x['client_cpu_ns']/(x['operations']*x['keys_per_op'])for x in rate),'memory':rate[0]['peak']}
  r['memory']={k:median(x['peak'][k]for x in rate) for k in ['rss_kib','pss_kib']}
  for k in ['p50','p95','p99','p999']:r[k+'_ns']=median(x['request'][k]for x in tail)
  absolute.append(r)
 r=label.copy()
 for m,mode,calc in [('throughput','speed',lambda x:x['operations']/x['wall_ns']),('cpu','speed',lambda x:x['cpu_ns']/x['operations']),('p999','latency',lambda x:x['request']['p999'])]:
  a=[calc(by[i,mode,'fold'])/calc(by[i,mode,'std'])for i in range(6)];r[m]={'median':median(a),'min':min(a),'max':max(a),'wins':sum(x>1 if m=='throughput'else x<1 for x in a)}
 paired.append(r)
(p/'network-summary.json').write_text(json.dumps({'absolute':absolute,'paired':paired},indent=2)+'\n')
for x in paired:print(x)
print('memory shape',absolute[0]['memory'])
