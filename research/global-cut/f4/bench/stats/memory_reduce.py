import csv,json,statistics as st,itertools
from pathlib import Path
p=Path('.')
g={}
for host in ['0js','78t','bad']:
    for line in (p/host/'memory.jsonl').read_text().splitlines():
        r=json.loads(line);m=r['metrics'];key=(host,r['pair'],r['writers'],r['size'],r['keys'],r['work'],r['arm'])
        assert r['returncode']==0
        d=g.setdefault(key,{})
        if r['timed']:d.update(p99_ns=m['p99_ns'],p999_ns=m['p999_ns'])
        else:d.update(ops_s=m['ops_s'],cpu_ns_op=m['cpu_ns_op'],rss_mib=m['rss_kib']/1024)
def write(n,rs):
    with open(n,'w',newline='') as f:
        w=csv.DictWriter(f,fieldnames=rs[0]);w.writeheader();w.writerows(rs)
rows=[dict(host=h,pair=i,writers=t,size=b,keys=n,work=w,arm=a,**v) for (h,i,t,b,n,w,a),v in g.items()]
write('memory-rounds.csv',rows)
s=[]
for t,b,n,w in itertools.product([1,4],[64,4096],[256,4096],['read','write','mixed80']):
    ids=[(h,i) for h in ['0js','78t','bad'] for i in [0,1]]
    for k in ['ops_s','cpu_ns_op','p99_ns','p999_ns','rss_mib']:
        x=[g[h,i,t,b,n,w,'nazo'][k] for h,i in ids];y=[g[h,i,t,b,n,w,'kevy'][k] for h,i in ids]
        rr=[a/bb for a,bb in zip(x,y)]
        s.append(dict(writers=t,size=b,keys=n,work=w,metric=k,nazo=st.median(x),kevy=st.median(y),ratio=st.median(rr),lo=min(rr),hi=max(rr),nz_high=sum(z>1 for z in rr),n=len(rr)))
write('memory-pairs.csv',s)
for x in s:
 if x['metric']=='ops_s': print(x['writers'],x['size'],x['keys'],x['work'],int(x['nazo']),int(x['kevy']),round(x['ratio'],3),x['nz_high'])
