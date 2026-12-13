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

from subprocess import check_output
plan=check_output([sys.executable,'-B',here/'plan.py'])
expected=list(map(json.loads,plan.splitlines()))
assert len(expected)==576
for bag in sorted((here/'raw').glob('native-*.json')):
    tag=bag.stem
    host=tag[7:]
    r=receipts(45,tag)
    for k in ('linked','timed','done-short','rc'):
        assert r['../'+k]==0,k
    sources={'pr': ('75e65c80a9044fedb91ba505484113e3cbda616c','b4ecf83f82b5321e2a76736a40d360cfa51e3c0d'),
       'base':('d28657aba0933adfd52340c779aad594d3a1e389','50d81476243430e229c3883ef38b343a6c2ff914'),
       'roll':('ad08cee719f5b43a877e66db6b7111cb8e0f1fe5','288b569737445fdf697870a2c7f6d49bfc8633cf'),
       'reuse':('0234aab5243fa112cf8b19355d7c490cd31093b4','288b569737445fdf697870a2c7f6d49bfc8633cf'),
       'local':('62b78a87102668922caa8931913a56c25dae72ac','288b569737445fdf697870a2c7f6d49bfc8633cf')}
    current=links(r,'links45.txt')
    local_check(current)
    prior=links(receipts(33,'roll-'+host),'links.txt')
    assert current['out/plan.txt']==hashlib.sha256(plan).hexdigest()
    for k in ('embedded.rs','window.py','cases.py'):
        assert current[k]==prior[k]
    def elf(a):return current['bin/'+a+'/embedded-native']
    assert elf('base')==elf('self')==elf('parent')==prior['bin/base/embedded-native']
    assert elf('roll')==prior['bin/local/embedded-native']
    assert elf('reuse')==links(receipts(35,'reuse-'+host),'links35.txt')['off/bin/local/embedded-native']
    assert elf('local')==links(receipts(40,'heap-'+host),'links40.txt')['off/bin/local/embedded-native']
    for a,se in sources.items():
        loc='dbb09d76649d6fc1d619ac6e51c3f5b3e93823ba' if a=='base' else 'a11a71c3ba44b6b0da5b1b14b336c277360ac038'
        assert r[a+'.tree']['lines'][0].split()[1:]==[*se,loc],a
        lines=r['measured-'+a+'.id']['lines']
        assert lines[3].split()[0]==elf(a) and 'Build ID' in lines[4]
        if a=='pr':assert lines[1].split()[0]==r['pr.id']['lines'][0].split()[0]
    schedule('short',576,{'base','self','pr','roll','reuse','local'})
    for x,y in zip(rows('short',576),expected,strict=True):
        assert (x['r'],x['arm'],x['phase'])==(y['r'],y['arm'],y['phase'])
        assert all(x[k]==v for k,v in y['cell'].items())
        assert x['steal_cpus']==list(range(144 if host=='iqu' else 168,152 if host=='iqu' else 176,2))
        assert x['p50']<=x['p95']<=x['p99']<=x['p999'] and x['cpu_ns']>0 and x['Pss']>0
    print(tag,'matched frozen schedule and all 576 samples to the arm and source receipts')
