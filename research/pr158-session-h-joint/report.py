"""Recompute medians and all same-round changes. Require exact scheduled order and same completed work."""
import csv, json, random, sys
from pathlib import Path
from statistics import median as md
def write(p, rows):
    with p.open('w',encoding='utf8',newline='') as f:
        w=csv.DictWriter(f,fieldnames=rows[0],lineterminator='\n')
        w.writeheader()
        w.writerows(rows)
def report(directory,arms,ids,scale=1,active=False):
    cells=[('get',16,16,64),('set',16,16,64),('mget',16,16,64),('mix',16,16,64),('get',64,16,4096),('get',1,1,64),('ping',16,16,64),('miss',16,16,64)]
    blocks=[120,80,45,100,10,6,120,120]
    prefix='active-' if active else ''
    if active:
        cells=[('get',16,4,64),('mget',16,4,64),('mix',16,4,64)]
        blocks=[18,7,18]
    rows=[json.loads(line) for line in (directory/('active.jsonl' if active else 'service.jsonl')).read_text().splitlines()]
    rng=random.Random(655159 if active else 202612120655)
    by={}
    it=iter(rows)
    for block in range(3):
        orders={i:rng.sample(arms,len(arms)) for i in ids}
        for lane in (0,1):
            for i in rng.sample(ids,len(ids)):
                for a in orders[i][::-1] if lane else orders[i]:
                    row=next(it)
                    k=(a,block*2+lane,*cells[i])
                    assert tuple(row[x] for x in ('arm','r','op','p','n','size'))==k
                    assert row['work']==blocks[i]*scale*2560*row['n']
                    assert abs(row['qps']-row['work']*1e9/row['ns'])<1
                    assert 0<row['p50']<=row['p95']<=row['p99']<=row['p999']
                    assert row['pss']<=row['rss'] and row['cpu']>0
                    assert k not in by
                    by[k]=row
    assert len(rows)==len(by)
    metrics=('qps','cpu','cli','cores','pss','anon','rss','p50','p95','p99','p999')
    absolute=[];pairs=[]
    for i in ids:
        cell=cells[i];meta=dict(zip(('op','p','n','size'),cell))
        for a in arms:
            ss=[by[(a,r,*cell)] for r in range(6)]
            absolute.append(dict(**meta,arm=a,work=ss[0]['work'],**{m:md(x[m] for x in ss) for m in metrics}))
        # Zero-based first arm is the reference. 'self' uses the reference executable (J1 special case).
        for a in arms[1:]:
            b='composed' if a=='self' and 'composed' in arms else arms[0]
            for m in metrics:
                d=[100*(by[(a,r,*cell)][m]/by[(b,r,*cell)][m]-1) for r in range(6)]
                pairs.append(dict(**meta,candidate=a,reference=b,metric=m,
                    **{f'r{r+1}':round(v,5) for r,v in enumerate(d)},paired=round(md(d),5),
                    median_abs=round(md(map(abs,d)),5),positive=sum(v>0 for v in d)))
    write(directory/(prefix+'medians.csv'),absolute)
    write(directory/(prefix+'pairs.csv'),pairs)
    print(directory,len(rows),'windows',len(absolute),'medians',len(pairs),'contrasts')
if __name__=='__main__':
    p,arms,ids,scale=sys.argv[1:]
    report(Path(p),arms.split(','),list(map(int,ids)),1 if scale=='active' else int(scale),scale=='active')
