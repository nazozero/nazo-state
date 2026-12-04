import csv,json,math,random,sys,statistics
from collections import defaultdict
from pathlib import Path
from statistics import mean, median, geometric_mean as gm
base=Path(__file__).resolve().parent
prev=Path(sys.argv[1]) if len(sys.argv)>1 else base.parent/'nazo-blockers251'
def save(filename,rows):
 with (base/filename).open('w',encoding='utf-8-sig',newline='') as f:
  w=csv.DictWriter(f,list(dict.fromkeys(k for z in rows for k in z)))
  w.writeheader();w.writerows(rows)
obs=[];arrays=defaultdict(dict);ab=[];pairs=[];gates=[]
for host in ('3q0','j80','pe9','jdk'):
 for file,count in [('trial',128),('reopen',12)]:
  lines=((base if host=='jdk' else prev)/(host+'-'+file+'.jsonl')).read_text().splitlines()
  assert len(lines)==count
  for line in lines:
   x=json.loads(line); assert x['host']==host
   m=x['m'];case=x.get('case','reopen')
   z=dict(host=host,case=case,round=x['r'],arm=x['arm'],label=x.get('label'),slot=x.get('slot'))
   if case=='scheduled':
    assert m['ops']==131072
    z.update(qps=m['ops_s'],p95_us=m['p95_us'],p99_us=m['p99_us'],p999_us=m['p999_us'],end_p99_us=m['scheduled_p99_us'],lag_p99_us=m['lag_p99_us'])
   elif case=='verify':
    assert m['ops']==128 and m['pipeline']==1
    z.update(qps=m['qps'],p95_us=m['p95'],p99_us=m['p99'],p999_us=m['p999'],server_us=m['server_us'],client_us=m['client_us'],pss_mib=m['server_mib'],wall_ms=m['ms'])
   else:
    assert m['verified']==128 and m['ops']==2048
    z.update(qps=m['ops_s'],p95_us=m['p95_ns']/1000,p99_us=m['p99_ns']/1000,cpu_us=m['cpu_ns_op']/1000,reopen_ms=m['reopen_us']/1000,pss_mib=m['pss_kib']/1024)
   obs.append(z)
 for case in ('scheduled','verify','reopen'):
  ss=[x for x in obs if x['host']==host and x['case']==case]
  metrics=list(ss[0])[6:];nr=6 if case=='reopen' else 16
  for arm in ('Base','Fast'):
   armobs=[x for x in ss if x['arm']==arm]
   ab.append(dict(host=host,case=case,arm=arm,n=len(armobs),**{k:median(x[k] for x in armobs) for k in metrics}))
  for k in metrics:
   series=[]
   for i in range(nr):
    a,b=([x for x in ss if x['arm']==arm and x['round']==i] for arm in ('Base','Fast'))
    if case!='reopen':assert {x['label'] for x in a}=={0,2} and {x['label'] for x in b}=={1,3}
    aa,bb=gm(x[k] for x in a),gm(x[k] for x in b)
    series.append(math.log(bb/aa))
    pairs.append(dict(host=host,case=case,round=i,metric=k,base=aa,candidate=bb,ratio=bb/aa))
   arrays[case,k][host]=series
for (case,k),per in arrays.items():
 for scope,hosts in [('original',['3q0','j80','pe9']),('new',['jdk']),('all',sorted(per))]:
  v=[per[h] for h in hosts];rng=random.Random(77731)
  boot=sorted(math.exp(mean(mean(rng.choices(a,k=len(a))) for a in v)) for _ in range(3000))
  gates.append(dict(scope=scope,case=case,metric=k,n=sum(map(len,v)),ratio=math.exp(mean(map(mean,v))),lower=boot[149],upper=boot[2849]))
save('abs.csv',ab);save('pairs.csv',pairs);save('gates.csv',gates);save('rounds.csv',[x for x in obs if x['host']=='jdk'])
wide={}
for x in pairs:
 if x['host']!='jdk':continue
 k=(x['case'],x['round'])
 row=wide.setdefault(k,dict(case=k[0],round=k[1]))
 for s in ('base','candidate','ratio'):row[x['metric']+'_'+s]=x[s]
save('jdk-pairs.csv',wide.values())
for x in ab:
 if x['host']=='jdk':print(x)
for x in gates:
 if (x['case'],x['metric']) in [('verify','qps'),('verify','p99_us'),('scheduled','p99_us'),('reopen','reopen_ms'),('reopen','p99_us')]:print(x)

