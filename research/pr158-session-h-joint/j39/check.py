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

tag='arg-iqu'
r=receipts(39,tag)
for k in ('profile.rc','profiled','counted','built','built-first','checked-first','guard.rc','first.rc','linked','timed','done-short','done-large','done-service','rc'):
    assert r['../'+k]==0,k
assert r['../meter.rc']==1
for k,h in [('anchor','b4ecf83f82b5321e2a76736a40d360cfa51e3c0d'),('first','3c75d90060861aa7733ce1af2c1cd2b3bf30b59a')]:
    assert r[k+'.tree']['lines'][0].split()[1:]==['75e65c80a9044fedb91ba505484113e3cbda616c',h,'a11a71c3ba44b6b0da5b1b14b336c277360ac038']
cur=links(r,'links39.txt')
old=links(receipts(33,'roll-iqu'),'links.txt')
local_check(cur)
assert cur['tcp/bin/anchor']==cur['tcp/bin/self']!=cur['tcp/bin/first']
assert cur['tcp/bin/base']==old['tcp/bin/base']
assert cur['tcp/client']==old['tcp/client']
for k in ('anchor','first'):
    assert cur['tcp/bin/'+k]==r[k+'.id']['lines'][0].split()[0]
    assert cur['bin/sessions-'+k+'-builtin']==r['embedded-'+k+'.id']['lines'][0].split()[0]
for s in rows('samples',10):
    assert s['total']>=s['elf']>0 and s['work']>0 and s['owners']['resp::Args']>0
measure=rows('counts',28)
assert rows('requests',1)==measure[:1]
for i in range(0,28,4):
    group=measure[i:i+4]
    assert [x['n'] for x in group]==[1,2,8,256]
    assert all(x['fixed']==group[0]['fixed'] and x['op']==group[0]['op'] for x in group)
    for k,v in group[0]['calls'].items():
        d=group[1]['calls'][k]-v
        assert all(t['calls'][k]==v+d*(t['n']-1) for t in group)
for x in rows('wire',2):
    assert x['counts_histogram_reset'] and x['slowlog_binary_limits'] and x['no_stale_args']
a,b=rows('edge',2)
assert a['digest']==b['digest'] and a['requests']==b['requests']==44 and a['counters']==b['counters']
for mode in (False,True):
    a,b=[x for x in rows('client-view',4) if x['sentinel']==mode]
    assert a['sha256']==b['sha256'] and a['count']==b['count']>0
for p,n in [('short',216),('large',108),('service',216)]:
    schedule(p,n,{'anchor','self','first'}|({'base'} if p=='service' else set()))
print(tag,'verified profiles, first and subsequent getters, wire controls and 540 windows')
