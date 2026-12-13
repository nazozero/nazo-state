"""Check identities, selectors, matched work and typed results separately from timing."""
from pathlib import Path
from collections import defaultdict
import hashlib,json,sys
here=Path(__file__).resolve().parent
tag='string-iqu'
r=json.loads((here/'raw'/(tag+'.json')).read_bytes())['receipts']
prev=json.loads((here.parent/'j35/raw/reuse-iqu.json').read_bytes())['receipts']
for k in ('checked','built','timed','guard.rc','build.rc','prep.rc','passed','done-short','done-large','done-service','rc'):
    assert r['../'+k]==0,k
for k,h in [('decode','1b72ab36a66e3cb6e12a5b7b743e311342e69572'),('checked-reuse','bb70494984e6cc426186efeeb2ee512b6a2a35db')]:
    assert r[k+'.tree']['lines'][0].split()[1:]==[h,'288b569737445fdf697870a2c7f6d49bfc8633cf','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
def links(rec,k):
    return {s:h for h,s in (v.split('  ',1) for v in rec[k]['lines'])}
cur=links(r,'links37.txt')
old=links(prev,'links35.txt')
for name,h in cur.items():
    if '/' not in name and (here/name).is_file():
        assert hashlib.sha256((here/name).read_bytes()).hexdigest()==h,name
for fmt in ('bin/{}/embedded-native','wide/bin/{}/embedded-native','tcp/bin/{}'):
    assert cur[fmt.format('anchor')]==cur[fmt.format('self')]!=cur[fmt.format('local')]
for prefix,fmt in [('bench/','tcp/bin/{}'),('off/','bin/{}/embedded-native')]:
    for a,b in [('anchor','local'),('pr','pr'),('base','base')]:
        assert cur[fmt.format(a)]==old[prefix+fmt.format(b)]
assert r['decode.id']['lines'][0].split()[0]==cur['tcp/bin/local']
assert len(r['guard.txt']['lines'])==2
root=Path(sys.argv[1])/'original'/tag
def rows(name,n):
    data=list(map(json.loads,(root/(name+'.jsonl')).read_bytes().splitlines()))
    assert len(data)==n,name
    return data
for a in ('anchor','local'):
    tests=rows('oracle-'+a,24)
    assert all(t['allocs']==t['drop'] for t in tests)
    for borrow in (False,True):
        t=next(t for t in tests if t['kind']=='typed' and t['n']==4 and t['borrow']==borrow)
        assert t['allocs']==(12 if a=='anchor' else 0)+int(not borrow)
for part,n,arms,ops in [('preflight',4,['anchor','base'],['mixed4','binary16']),('proof',16,['anchor','local','pr','base'],['mixed4','mixed16','binary4','binary16'])]:
    assert {(x['arm'],x['op']) for x in rows(part,n)}=={(a,o) for a in arms for o in ops}
for part,n in [('short',360),('large',180),('service',390)]:
    arms={'anchor','local','self'}
    if part!='large':arms.update(('pr','base'))
    order=defaultdict(list)
    for i,d in enumerate(rows(part,n)):
        if part!='service':
            assert d['complete'] and i==d['index'] and d['work']==d['n']*16*d['batches']
        else:
            assert d['work']>0 and not d['work']%(d['n']*d['p'])
        key=(d['op'],d['n'],d['size'],d.get('p'),d['work'])
        order[(key,d['r'])].append(d['arm'])
    assert len(order)*len(arms)==n
    for (key,rep),seq in order.items():
        assert set(seq)==arms and len(arms)==len(seq)
        assert seq==order[(key,rep^1)][::-1]
print('J37 release binaries, typed checks, ownership, work and reverse orders verified')
