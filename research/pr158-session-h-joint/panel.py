"""Verify the measured order, completed work, A/A aliases and tails before reporting."""
import json, random, sys
from pathlib import Path
from statistics import median as md
from report import write

def plan(name,arms):
    if name=='api':
        rng=random.Random(158655)
        for r in range(6):
            cells=[(s,o,1,32,65536) for s in ('commands','request') for o in ('get','set','mixed20')]
            for cell in rng.sample(cells,len(cells)):
                j=(r//2)%len(arms)
                seq=arms[j:]+arms[:j]
                for a in seq[::-1] if r%2 else seq:yield (a,r,*cell)
        return
    rng=random.Random(158164655)
    cells={
        'options':[(s,o,n,64,32768) for s in ('request',) for o in ('get','set') for n in (1,4)],
        'short':[(s,o,n,64,32768) for s in ('request','commands') for o in ('get','set','mixed20') for n in (1,4)],
        'large':[('commands','set',n,size,it) for size,it in ((4096,12288),(16384,4096)) for n in (1,4)]+
            [('request','get',n,4096,12288) for n in (1,4)],
    }[name]
    for r in range(6):
        if not r%2:orders={k:rng.sample(arms,len(arms)) for k in cells}
        for cell in rng.sample(cells,len(cells)):
            for a in orders[cell][::-1] if r%2 else orders[cell]:yield (a,r,*cell)

def summarize(folder,name,arms):
    rows=[json.loads(line) for line in (folder/(name+'.jsonl')).read_text().splitlines()]
    cells={}
    metrics=['qps','cpu','cores','pss','rss','anon','p50','p95','p99','p999']
    if name!='api':metrics+=['runqueue_per_op_ns']
    for expected,x in zip(plan(name,arms),rows,strict=True):
        a=x['arm'].removesuffix('-builtin')
        r,s,o,n,size,k=x['r'],x['surface'],x['op'],x.get('n',1),x.get('size',32),x['batches']
        assert (a,r,s,o,n,size,k)==expected,(expected,x)
        assert x['work']==n*k*16 and abs(x['qps']-1e9*x['work']/x['ns'])<=1
        assert x['pss']<=x['rss'] and x['cpu']>0
        assert abs(x['cpu']-x['cpu_ns']/x['work'])<=.001
        assert 0<x['p50']<=x['p95']<=x['p99']<=x['p999']
        x['cores']=x['cpu_ns']/x['ns']
        if name=='api':
            for f in ('p50','p95','p99','p999'):x[f]=round(x[f]*1000)
        else:x['runqueue_per_op_ns']=x['runqueue_ns']/x['work']
        cell=cells.setdefault((s,o,n,size),{})
        assert (a,r) not in cell
        cell[a,r]=x
    data=[];comparisons=[]
    for key,z in sorted(cells.items()):
        meta=dict(zip(['surface','op','n','bytes'],key))
        assert len(z)==len(arms)*6
        for a in arms:
            data.append(dict(**meta,arm=a,work=z[a,0]['work'],**{f:round(md(z[a,r][f] for r in range(6)),6) for f in metrics}))
        b=arms[0]
        for a in arms[1:]:
            for f in metrics:
                raw=[z[b,r][f] for r in range(6)]
                if f.startswith('runqueue') or 0 in raw:continue
                d=[100*(z[a,r][f]/raw[r]-1) for r in range(6)]
                comparisons.append(dict(**meta,candidate=a,reference=b,metric=f,
                  **{f'r{r+1}':round(v,5) for r,v in enumerate(d)},paired=round(md(d),5),
                  median_abs=round(md(map(abs,d)),5),positive=sum(v>0 for v in d)))
    write(folder/(name+'-medians.csv'),data)
    write(folder/(name+'-pairs.csv'),comparisons)
    print(name,len(rows),'windows',len(data),'medians',len(comparisons),'contrasts')

if __name__=='__main__':
    path,arms,*parts=sys.argv[1:]
    for name in parts:summarize(Path(path),name,['composed','self','cpuOff','histOff'] if name=='options' else arms.split(','))
