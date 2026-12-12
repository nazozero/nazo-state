"""Enforce the full order and workload, including A/A aliases. No outlier filtering."""
import sys,json,runpy,statistics
from pathlib import Path
from report import write
from contrast import blocks,rows
def report(directory,script,arms,refs,alias):
    p=Path(directory)
    rng=runpy.run_path(str(p/script))['plan']
    raw=[json.loads(line) for line in (p/'screen.jsonl').read_text().splitlines()]
    for (arm,r,c),x in zip(rng(arms),raw,strict=True):
        l,o,n,s,k,it=c
        assert (arm,r,l,o,n,s,k,n*k*it)==tuple(x[f] for f in ('arm','r','layer','op','n','size','keys','work'))
        assert x['qps']==round(1e9*x['work']/x['ns']) and x['cpu']==round(x['cpu_ns']/x['work'],3)
    identities={name.split('/')[-1].removesuffix('-direct'):sha for sha,name in (line.split() for line in (p/'links.txt').read_text().splitlines())}
    assert set(identities)==set(arms) and identities[arms[0]]==identities[alias]
    med=[]
    for key,cells in sorted(blocks(p,'screen').items()):
        assert len(cells)==6*len(arms)
        dims=dict(zip(('layer','op','batch','n','size','keys'),key[:6]))
        for a in arms:
            med.append(dict(**dims,arm=a,work=cells[a,0]['work'],
                 **{f:statistics.median(cells[a,i][f] for i in range(6)) for f in ('qps','cpu','pss','anon','rss','p50','p95','p99','p999')}))
    write(p/'medians.csv',med)
    write(p/'pairs.csv',list(rows(p,['screen'],refs)))
    print(len(raw),'complete windows',len(med),'medians')
if __name__=='__main__':
    d,script,arms,comparisons,alias=sys.argv[1:]
    report(d,script,arms.split(','),[x.split('/') for x in comparisons.split(',')],alias)
