"""Check the fixed schedules and work counts of native API and telemetry read controls."""
from pathlib import Path
import itertools,json,random,sys
from report import write,md

def schedule(kind, arms):
    if kind=='read':
        g=random.Random(655105)
        for i in range(6):
            if not i%2:order=g.sample(arms,len(arms))
            for a in order[::-1] if i%2 else order:
                for op in ('stats','commands','hist'):yield a,i,'info',op,1,4096
    elif kind=='native':
        g=random.Random(158655)
        jobs=list(itertools.product(('byte','native'),('set','get','mix'),(1,4)))
        for i in range(6):
            for layer,op,n in g.sample(jobs,len(jobs)):
                j=i//2%len(arms)
                order=arms[j:]+arms[:j]
                for a in order[::-1] if i%2 else order:
                    yield a,i,layer,op,n,n*256*2*(4000 if op=='mix' else 4096)
    else:raise ValueError(kind)

def run(folder,kind,arms):
    cells={}
    metrics=['qps','cpu','p50','p99']
    if kind=='native':metrics+=['pss','rss','anon','p95','p999']
    raw=(folder/(kind+'.jsonl')).read_text().splitlines()
    for line,expected in zip(raw,schedule(kind,arms),strict=True):
        v=json.loads(line)
        a,r,b,o,n,w=v['arm'],v['r'],v.get('layer','info'),v['op'],v['n'],v['work']
        assert (a,r,b,o,n,w)==expected,(v,expected)
        assert abs(v['qps']-w*1e9/v['ns'])<1
        if kind=='native':
            assert v['keys']==256 and v['size']==64 and v['mode']=='builtin'
            assert abs(v['cpu']-v['cpu_ns']/w)<.001 and 0<v['pss']<=v['rss']
            v['p50'],v['p95'],v['p99'],v['p999']=v['batch64']
            assert v['p50']<=v['p95']<=v['p99']<=v['p999']
        else:assert v['p']==16
        assert 0<v['p50']<=v['p99'] and v['cpu']>0
        cells.setdefault((b,o,n,w),{})[a,r]=v
    absolute=[];paired=[]
    for key,values in cells.items():
        meta=dict(zip(['layer','op','n','work'],key))
        ref=arms[0]
        for a in arms:
            absolute.append(dict(**meta,arm=a,**{k:md(values[a,i][k] for i in range(6)) for k in metrics}))
            if a==ref:continue
            for f in metrics:
                d=[(values[a,i][f]/values[ref,i][f]-1)*100 for i in range(6)]
                paired.append(dict(**meta,candidate=a,reference=ref,metric=f,
                     **{f'r{i+1}':round(x,5) for i,x in enumerate(d)},paired=round(md(d),5),
                     median_abs=round(md(map(abs,d)),5),positive=sum(x>0 for x in d)))
    write(folder/(kind+'-medians.csv'),absolute);write(folder/(kind+'-pairs.csv'),paired)
    print(kind,len(raw),'windows',len(absolute),'medians',len(paired),'contrasts')

if __name__=='__main__':
    folder,kind,arms=sys.argv[1:]
    run(Path(folder),kind,arms.split(','))
