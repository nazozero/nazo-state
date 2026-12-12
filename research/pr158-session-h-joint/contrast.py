"""Compare actual arms in a matched panel. Reuses original validated JSONL, no unpaired estimates."""
import json,sys,collections
from pathlib import Path
from statistics import median
from report import write

def blocks(outdir,name):
    cells=collections.defaultdict(dict)
    for line in (outdir/(name+'.jsonl')).read_text().splitlines():
        v=json.loads(line)
        arm=v['arm'].removesuffix('-builtin')
        k=(v.get('surface',v.get('layer','tcp')),v['op'],v.get('p',64 if 'layer' in v else 16),v.get('n',1),v.get('size',32),v.get('keys',0),v.get('threshold','-'))
        cell=cells[k]
        if 'batch64' in v:
            v['p50'],v['p95'],v['p99'],v['p999']=v['batch64']
        if name=='api':
            for s in ['p50','p95','p99','p999']:v[s]=round(1000*v[s])
        v['arm']=arm
        assert (arm,v['r']) not in cell
        cell[arm,v['r']]=v
    return cells

def rows(outdir,names,comparisons):
    for panel in names:
        for key,cell in sorted(blocks(outdir,panel).items()):
            meta=dict(zip(('surface','op','batch','n','size','keys','threshold'),key))
            for a,b in comparisons:
                if (a,0) not in cell or (b,0) not in cell:continue
                assert len({cell[x,i]['work'] for x in (a,b) for i in range(6)})==1
                for f in ('qps','cpu','p99','pss'):
                    if f not in cell[a,0]:continue
                    p,q=([cell[x,i][f] for i in range(6)] for x in (a,b))
                    d=[100*(x/y-1) for x,y in zip(p,q)]
                    yield dict(panel=panel,**meta,candidate=a,reference=b,metric=f,
                               before=median(q),after=median(p),
                               **{f'r{i+1}':round(x,4) for i,x in enumerate(d)},
                               paired=round(median(d),4),absdev=round(median(map(abs,d)),4),positive=sum(x>0 for x in d))

if __name__=='__main__':
    d,names,cases,out=sys.argv[1:]
    data=list(rows(Path(d),names.split(','),[x.split('/') for x in cases.split(',')]))
    write(Path(d)/out,data)
    print(len(data),'matched contrasts')
