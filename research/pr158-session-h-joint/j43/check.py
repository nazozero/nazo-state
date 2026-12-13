"""Verify source, instruments and balanced fixed-work windows separately from measured changes."""
from pathlib import Path
from collections import defaultdict
import hashlib,json,sys
here=Path(__file__).resolve().parent
def receipts(j,t):
    return json.loads((here.parent/('j'+str(j))/'raw'/(t+'.json')).read_bytes())['receipts']
def links(r,k):
    return {s:h for h,s in (v.split('  ',1) for v in r[k]['lines'])}
def local_check(paths):
    for name,h in paths.items():
        if '/' not in name and (here/name).is_file():
            assert hashlib.sha256((here/name).read_bytes()).hexdigest()==h,name
def rows(name,n):
    data=list(map(json.loads,(Path(sys.argv[1])/'original'/tag/(name+'.jsonl')).read_bytes().splitlines()))
    assert len(data)==n,name
    return data
def schedule(panel,n,arms):
    order=defaultdict(list)
    for i,d in enumerate(rows(panel,n)):
        if panel!='service':
            if 'complete' in d:assert d['complete'] and d['index']==i
            assert d['work']==d['n']*16*d['batches']
        else:assert d['work']>0 and d['work']%(d['n']*d['p'])==0
        key=(d.get('surface'),d['op'],d['n'],d['size'],d.get('p'),d['work'])
        order[(key,d['r'])].append(d['arm'])
    assert len(order)*len(arms)==n
    for (key,rep),seq in order.items():
        assert set(seq)==arms and len(arms)==len(seq)
        assert seq==order[(key,rep^1)][::-1]
        assert 0<=rep<6
    assert set(r for k,r in order)==set(range(6))

tag='binding-pu5'
r=receipts(43,tag)
for k in ('anchor.rc','build.rc','guard.rc','layouts.rc','built-bound','built','checked-bound','linked','timed','done-short','done-large','done-long','done-service','rc'):
    assert r['../'+k]==0,k
assert r['anchor.tree']['lines'][0].split()[1:]==['75e65c80a9044fedb91ba505484113e3cbda616c','b4ecf83f82b5321e2a76736a40d360cfa51e3c0d','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
assert r['bound.tree']['lines'][0].split()[1:]==['75e65c80a9044fedb91ba505484113e3cbda616c','c2a7d5404948fd212b568f3c05fa52ba804c327b','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
cur=links(r,'links43.txt')
local_check(cur)
assert cur['tcp/bin/anchor']==cur['tcp/bin/self']!=cur['tcp/bin/bound']
for k in ('anchor','bound'):
    assert cur['tcp/bin/'+k]==r[k+'.id']['lines'][0].split()[0]
    assert cur['bin/sessions-'+k+'-builtin']==r['embedded-'+k+'.id']['lines'][0].split()[0]
    assert cur['bin/life-'+k+'-builtin']==r['churn-'+k+'.id']['lines'][0].split()[0]
assert r['traits.txt']['lines']==['anchor Send+Sync','bound Send+Sync']
assert r['layout.txt']['lines']==['H43 Record=408 Context=40 Scope=88 refs=1,1,2,1,1','H43 Record=416 Context=40 Scope=88 refs=1,2,2,2,1']
for x in rows('wire',2):
    assert x['counts_histogram_reset'] and x['slowlog_binary_limits'] and x['no_stale_args']
a,b=rows('edge',2)
assert a['digest']==b['digest'] and a['requests']==b['requests']==44 and a['counters']==b['counters']
for mode in (False,True):
    a,b=[x for x in rows('client-view',4) if x['sentinel']==mode]
    assert a['sha256']==b['sha256'] and a['count']==b['count']>0
for p,n in [('short',216),('large',108),('long',108),('service',162)]:
    schedule(p,n,{'anchor','self','bound'})
print(tag,'verified ELF references, wire controls, layouts and 594 windows')

tag='binding-iqu'
if (here/'raw'/(tag+'.json')).exists():
    q=receipts(43,tag)
    for item in ('linked','timed','done-short','done-long','build.rc','built-bound','rc'):
        assert q['../'+item]==0,item
    for arm in ('anchor','bound'):
        assert q[arm+'.tree']['lines']==r[arm+'.tree']['lines']
    cur=links(q,'links43.txt')
    local_check(cur)
    root=links(receipts(39,'arg-iqu'),'links39.txt')
    for arm in ('anchor','bound'):
        assert cur[arm+'/target-builtin/release/nazo-state-server']==q[arm+'.id']['lines'][0].split()[0]
        assert cur['bin/sessions-'+arm+'-builtin']==q['embedded-'+arm+'.id']['lines'][0].split()[0]
        assert cur['bin/life-'+arm+'-builtin']==q['churn-'+arm+'.id']['lines'][0].split()[0]
    assert cur['bin/sessions-anchor-builtin']==root['bin/sessions-anchor-builtin']
    assert cur['bin/sessions-anchor-builtin']!=cur['bin/sessions-bound-builtin']
    assert q['traits.txt']['lines']==r['traits.txt']['lines']
    schedule('short',216,{'anchor','self','bound'})
    schedule('long',108,{'anchor','self','bound'})
    print(tag,'verified source equality, previous baseline, 324 embedded-only windows')
