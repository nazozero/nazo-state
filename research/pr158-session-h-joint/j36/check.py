"""Reconcile the fixed sample and operation sets with the frozen product identities."""
import json,hashlib,sys
from pathlib import Path
here=Path(__file__).resolve().parent
root=Path(sys.argv[1])/'original'/'mget-iqu'
r=json.loads((here/'raw'/'mget-iqu.json').read_bytes())['receipts']
for f in ('profile.rc','ok-anchor','ok-rank','ok-decode','gate.rc','passed','built','build.rc','done-large','done-short','timed','rc'):
    assert r['../'+f]==0,f
links={}
for f in ('sample.txt','control.txt','links.txt'):
    links.update({k:v for v,k in (s.split('  ',1) for s in r[f]['lines'])})
for k,v in links.items():
    if '/' not in k and (here/k).is_file():
        assert hashlib.sha256((here/k).read_bytes()).hexdigest()==v,k
assert links['bin/anchor/embedded-native']==links['bin/self/embedded-native']
assert links['wide/bin/anchor/embedded-native']==links['wide/bin/self/embedded-native']
def rows(path,n):
    data=list(map(json.loads,(root/(path+'.jsonl')).read_bytes().splitlines()))
    assert len(data)==n, path
    return data
for run in rows('sample',3):
    assert run['elf']==links['../joint33/bin/'+run['arm']+'/embedded-native']
    assert run['work']==67108864 and sum(run['modules'].values())==run['total']
    assert run['total']>=run['own']>0
for arm in ('anchor','rank','decode'):
    tests=rows('oracle-'+arm,24)
    assert all(t['allocs']==t['drop'] for t in tests)
    t=next(t for t in tests if t['kind']=='typed' and t['n']==4 and not t['borrow'])
    assert t['allocs']==(1 if arm=='decode' else 13)
for phase,n in (('short',336),('large',384)):
    data=rows(phase,n)
    for i,d in enumerate(data):
        assert d['index']==i and d['complete'] and d['n']*16*d['batches']==d['work']
    assert {d['arm'] for d in data} == {'anchor','rank','decode','self'} | ({'main','pr','release'} if phase=='short' else set())
print('H36: 3 release profiles, 72 allocation controls and 720 fixed-work windows verified')
