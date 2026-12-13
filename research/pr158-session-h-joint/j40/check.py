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

for f in sorted((here/'raw').glob('heap-*.json')):
    tag=f.stem
    r=receipts(40,tag)
    for k in ('checked','built','timed','guard.rc','build.rc','count-delta','passed','done-short','done-observed','done-service','rc'):
        assert r['../'+k]==0,k
    for k,h in [('delta','62b78a87102668922caa8931913a56c25dae72ac'),('checked-reuse','bb70494984e6cc426186efeeb2ee512b6a2a35db')]:
        assert r[k+'.tree']['lines'][0].split()[1:]==[h,'288b569737445fdf697870a2c7f6d49bfc8633cf','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
    cur=links(r,'links40.txt')
    old=links(receipts(35,tag.replace('heap-','reuse-')),'links35.txt')
    local_check(cur)
    for fmt in ('on/bin/{}/embedded-native','off/bin/{}/embedded-native','bench/tcp/bin/{}'):
        assert cur[fmt.format('anchor')]==cur[fmt.format('self')]!=cur[fmt.format('local')]
        for a,o in [('anchor','local'),('prior','anchor'),('pr','pr')]:
            if a=='pr' and fmt.startswith('on/'):continue
            assert cur[fmt.format(a)]==old[fmt.format(o)]
    for v in rows('capacity',2):
        assert v['oom_rejected'] and v['transitions']==34 and v['initial'][:2]==v['final'][:2]==[0,0]
    for v in rows('wire',2):
        assert v['watch_aborted'] and v['final_keys']==v['final_payload']==0
    assert {(x['arm'],x['op']) for x in rows('proof',16)}=={(a,o) for a in ('anchor','self','local','pr') for o in ('set','varset','varmix','limitset')}
    for x in rows('count-delta',5):
        assert x['completed']==x['calls']['touch']==x['calls']['edit']==1024
        if x['size']==4096:
            assert x['calls']['resize']==1024 and x['calls']['tracked']==x['calls']['state']==x['calls']['physical']==0
    schedule('observed',240,{'local','anchor','self','prior'})
    schedule('short',300,{'local','anchor','self','prior','pr'})
    schedule('service',312,{'local','anchor','self','pr'})
    print(tag,'verified 852 windows, source, exact work, ownership, wire and allocation controls')
