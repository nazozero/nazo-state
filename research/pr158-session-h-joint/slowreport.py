"""A slowlog-disabled control and a forced-capture control, each with GET and RESET costs."""
import json, sys, random
from pathlib import Path
from statistics import median as md
from report import write

def plan(arms):
    groups=[('get',64,12),('set',4096,4),('mget',64,6)]
    rng=random.Random(65515817)
    for r in range(6):
        if not r%2:order={(i,h):rng.sample(arms,len(arms)) for i in range(3) for h in (-1,0)}
        for i,t in rng.sample(list(order),len(order)):
            for a in order[i,t][::-1] if r%2 else order[i,t]:
                yield a,r,t,*groups[i]

def check(p,arms):
    data={}
    lines=(p/'slow.jsonl').read_text().splitlines()
    for src,(arm,r,t,op,size,n) in zip(lines,plan(arms),strict=True):
        x=json.loads(src)
        assert (x['arm'],x['r'],x['threshold'],x['op'],x['size'])==(arm,r,t,op,size)
        assert x['work']==n*16*2560 and x['n']==16 and x['p']==16 and x['rows']==(128 if t==0 else 0)
        assert 0<x['p50']<=x['p95']<=x['p99']<=x['p999'] and x['rss']>=x['pss']>0
        assert abs(x['work']*1e9/x['ns']-x['qps'])<1
        assert abs(x['work']*1e9/(x['ns']+x['read_ns']+x['reset_ns'])-x['qps_incl'])<1
        assert abs(x['cpu']+(x['read_cpu_ns']+x['reset_cpu_ns'])/x['work']-x['cpu_incl'])<=.006
        data.setdefault((op,size,t),{}).setdefault(arm,{})[r]=x
    med,pairs=[],[]
    for (op,size,t),arms_data in data.items():
        ref=arms_data[arms[0]]
        dims=dict(op=op,bytes=size,threshold=t)
        for a in arms:
            m={}
            for field in ('qps','cpu','pss','anon','rss','cores','p50','p95','p99','p999','cli',
                          'read_cpu_ns','reset_cpu_ns','read_ns','reset_ns','qps_incl','cpu_incl'):
                values=[arms_data[a][r][field] for r in range(6)]
                m[field]=md(values)
                if a==arms[0] or min(ref[r][field] for r in range(6))==0:continue
                diff=[100*(v/ref[r][field]-1) for r,v in enumerate(values)]
                pairs.append(dict(**dims,arm=a,metric=field,**{f'r{r+1}':round(v,4) for r,v in enumerate(diff)},
                    paired=round(md(diff),4),median_abs=round(md(map(abs,diff)),4),positive=sum(v>0 for v in diff)))
            med.append(dict(**dims,arm=a,**m))
    write(p/'slow-medians.csv',med)
    write(p/'slow-pairs.csv',pairs)
    print('slow',len(lines),'windows',len(med),'medians',len(pairs),'contrasts')

if __name__=='__main__':
    check(Path(sys.argv[1]),sys.argv[2].split(','))
