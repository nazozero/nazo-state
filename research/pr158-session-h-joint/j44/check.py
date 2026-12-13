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
        if panel=='long':assert d['work']==d['n']*262144 and d['p']==16
        elif panel!='service':
            if 'complete' in d:assert d['complete'] and d['index']==i
            assert d['work']==d['n']*16*d['batches']
        else:assert d['work']>0 and d['work']%(d['n']*d['p'])==0
        key=(d.get('surface'),d['op'],d['n'],d['size'],d.get('p'),d.get('threshold'),d['work'])
        order[(key,d['r'])].append(d['arm'])
    assert len(order)*len(arms)==n
    for (key,rep),seq in order.items():
        assert set(seq)==arms and len(arms)==len(seq)
        assert seq==order[(key,rep^1)][::-1]
        assert 0<=rep<6
    assert set(r for k,r in order)==set(range(6))

for f in sorted((here/'raw').glob('totals-*.json')):
    tag=f.stem
    r=receipts(44,tag)
    for k in ('checked','built','timed','guard.rc','build.rc','compile.rc','passed','done-short','done-long','run.rc'):
        assert r['../'+k]==0,k
    assert r['delta.tree']['lines'][0].split()[1:]==['43b8cd36f254f54fa4cbefea819f73d9b148031a','288b569737445fdf697870a2c7f6d49bfc8633cf','a11a71c3ba44b6b0da5b1b14b336c277360ac038']
    cur=links(r,'links44.txt')
    local_check(cur)
    assert cur['off/bin/anchor/embedded-native']==cur['off/bin/parent/embedded-native']==cur['off/bin/self/embedded-native']!=cur['off/bin/local/embedded-native']
    assert cur['off/bin/anchor/embedded-native']==links(receipts(35,tag.replace('totals','reuse')),'links35.txt')['off/bin/local/embedded-native']
    for k in ('levels','motion'):
        assert cur['bin/'+k+'-anchor']==cur['bin/'+k+'-self']!=cur['bin/'+k+'-local']
    for v in rows('capacity',2):
        assert v['oom_rejected'] and v['transitions']==34 and v['initial'][:2]==v['final'][:2]==[0,0]
    for v in rows('wire',2):
        assert v['watch_aborted'] and v['final_keys']==v['final_payload']==0
    assert {(x['arm'],x['op']) for x in rows('proof',12)}=={(a,o) for a in ('anchor','self','local') for o in ('set','varset','varmix','limitset')}
    assert len({(x['arm'],x['r'],x['shards'],x['full']) for x in rows('levels',180) if x['ns']>0 and x['payload']==7300})==180
    schedule('long',144,{'anchor','self','local'})
    for v in rows('long',144):
        assert (v['first_keys'],v['first_bytes'])==(v['n'],v['n']*40)
        assert (v['samples']>0)==(v['size']!=0)
        assert max(v['bad_keys'],v['bad_bytes'],v['mismatch'])<=v['samples']
        if v['arm']!='local':assert v['bad_keys']==v['bad_bytes']==0
    schedule('short',180,{'anchor','self','local'})
    print(tag,'checked all 324 timed workloads, 180 readback windows, controls and all settled reports')
