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

# The three instrumented probes run on pu5. Their output is separate from iqu production windows.
tag='retire-iqu'
r=receipts(46,tag)
old=receipts(43,'binding-iqu')
prev=links(old,'links43.txt')
cur=links(r,'links46.txt')
local_check(cur)
for k in ('rc','build.rc','built','linked','timed','done-long','done-short'):
    assert r['../'+k]==0,k
assert r['bound.tree']['lines']==old['bound.tree']['lines']
assert r['traits.txt']['lines']==['local Send+Sync']
assert cur['retired/target-builtin/release/nazo-state-server']==r['retired.id']['lines'][0].split()[0]
for name in ('sessions','life'):
    k='bin/'+name+'-'
    assert cur[k+'anchor-builtin']==cur[k+'self-builtin']==prev[k+'bound-builtin']
    assert cur[k+'pr-builtin']==prev[k+'anchor-builtin']
    assert cur[k+'local-builtin']==r[name+'.id']['lines'][0].split()[0]
    assert len({cur[k+v+'-builtin'] for v in ('anchor','pr','local')})==3
schedule('short',288,{'anchor','self','pr','local'})
schedule('long',144,{'anchor','self','pr','local'})
txt=(here/'correctness.txt').read_text()
for x in ('probe.rc','guard.rc','saw-anchor','saw-bound','saw-retired','checked'):
    assert '## '+x+'\n0\n' in txt
for t in ('anchor','bound','retired'):
    match=(r if t=='retired' else old)[t+'.tree']['lines'][0].split(' ',1)[1]
    assert '## out/pre-'+t+'.tree\nprobe '+match+'\n' in txt
    expect='before=(1, 1) after=(1, 1) monitor=false closed=(0, 0)' if t=='retired' else 'before=(8193, 1) after=(1, 1) monitor=true closed=(2, 0)'
    assert 'H46 '+t+' '+expect in txt
for n in (273,3,2,12,120):
    assert f'ok. {n} passed; 0 failed; 0 ignored;' in txt
for test in ('closed_embedded_clients_release_registration_without_listing','an_idle_handle_does_not_extend_the_runtime_borrow'):
    assert txt.count('::'+test+' ... ok')==2
print(tag,'verified 3 lifetime controls, 410 tests, H43 & PR binaries, 432 windows')
