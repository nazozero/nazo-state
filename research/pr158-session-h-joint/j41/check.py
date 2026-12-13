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

tag='inline-iqu'
r=receipts(41,tag)
for k in ('build.rc','guard.rc','built-focus','checked-focus','linked','timed','done-short','done-large','done-service','drive.rc'):
    assert r['../'+k]==0,k
assert r['focus.tree']['lines'][0].split()[1:]==['75e65c80a9044fedb91ba505484113e3cbda616c','997ccb573a364e90e33d119a0ca14f6ab6255f36','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
cur=links(r,'links41.txt')
old=links(receipts(39,'arg-iqu'),'links39.txt')
local_check(cur)
for k in ('tcp/client','tcp/rotate','tcp/turn.py','tcp/bin/anchor','bin/sessions-anchor-builtin','session_panel.py','sessions.rs'):
    assert cur[k]==old[k],k
assert cur['tcp/bin/anchor']==cur['tcp/bin/self']!=cur['tcp/bin/focus']
for k in ('anchor','focus'):
    assert cur['tcp/bin/'+k]==r[k+'.id']['lines'][0].split()[0]
    assert cur['bin/sessions-'+k+'-builtin']==r['embedded-'+k+'.id']['lines'][0].split()[0]
symbols={x['arm']:x for x in rows('elves',4)}
assert symbols['anchor']['accessors'] and not symbols['focus']['accessors']
for x in rows('wire',2):
    assert x['counts_histogram_reset'] and x['slowlog_binary_limits'] and x['no_stale_args']
a,b=rows('edge',2)
assert a['digest']==b['digest'] and a['requests']==b['requests']==44 and a['counters']==b['counters']
for mode in (False,True):
    a,b=[x for x in rows('client-view',4) if x['sentinel']==mode]
    assert a['sha256']==b['sha256'] and a['count']==b['count']>0
for p,n in [('short',216),('large',108),('service',162)]:
    schedule(p,n,{'anchor','self','focus'})
print(tag,'verified ELF references, wire controls and 486 windows')
