"""Reconcile frozen receipts with their original objects. Run at the repository root."""
import csv
import hashlib
import io
import itertools
import json
import re
import statistics
import subprocess
import tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = '1be418ac11b1df90e8291968b74f0a56ea16e70f'
ORIGINAL = 'e9531b91e65721b6353566b24a35a5e1d716a84c'
PREVIOUS = '8b23d5f6b51eca61a64819d047c0de6fc8e55fd8'
FINAL = '01927d9fb8b19c7429d279bd29315111f87b5611'
U = 'fead0e499d6968726c4178a46211d2a79c9187be:research/24011/'
E = '3a7e40ef26e96920383d1b1962acb2bd05c25572:research/explicit-stream-integration/'

def git(*args):
    return subprocess.check_output(['git',*args])
def blob(name):
    return git('show',name)
def digest(data):
    return hashlib.sha256(data).hexdigest()
def manifest(data):
    return {p:h for h,p in (s.split('  ',1) for s in data.decode().splitlines())}
def jsonlines(name):
    return [json.loads(line) for line in blob(E+name).splitlines()]
def differences(a):
    return git('diff','--name-only',a,FINAL).decode().splitlines()

result={'source_diffs':{a:differences(a) for a in (BASE,ORIGINAL,PREVIOUS)}}
for a,paths in ((BASE,['crates','src/store','src/store.rs','src/commit.rs','Cargo.lock','Cargo.toml','.github']),
                (ORIGINAL,['src/durable','src/durable.rs','src/journal.rs','tests']),
                (PREVIOUS,['src','tests','.github','Cargo.toml','Cargo.lock'])):
    subprocess.run(['git','diff','--exit-code',a,FINAL,'--',*paths],check=True)
entries=manifest(blob(E+'SHA256SUMS'))
assert all(digest(blob(E+p))==h for p,h in entries.items())
result['engineering_evidence_files']=len(entries)
lines=jsonlines('route.jsonl')
route={}
with tarfile.open(fileobj=io.BytesIO(blob(E+'trace.tar.gz'))) as tf:
    for r in lines:
        s=tf.extractfile(r['label']+'.strace').read().decode()
        reads=[(int(n),int(k)) for n,k in re.findall(r'read\(\d+<[^>]*?/state\.wal>,.*?, (\d+)\)\s+= (\d+)',s)]
        assert len(reads)==r['reads'] and sum(k for _,k in reads)==r['file_bytes']
        if r['label']=='memory':
            assert not reads and all(x not in s for x in ('state.wal','checkpoint.tmp','/.lock','fdatasync(','fsync('))
        route[r['label']]=reads
for key in ('service-write','service-sync','service-directory-only'):
    assert route[key]==route['production-write']==[(8192,8192),(33652766,33652766)]
assert route['explicit']==route['prior-auto-write'] and len(route['explicit'])==515
assert max(n for n,_ in route['explicit'])==65536
assert next(r['verified'] for r in lines if r['label']=='explicit')==8192
result['wal_reads']={k:len(v) for k,v in route.items()}
elf=json.loads((HERE/'elf.json').read_bytes())
with tarfile.open(fileobj=io.BytesIO(blob(E+'measured.tar.xz'))) as tf:
    for file,key in [('freeze_probe','measured-probe'),('nazo-state-server','measured-service')]:
        assert digest(tf.extractfile(file).read())==elf[key]['elf']
    assert digest(tf.extractfile('fixture/state.wal').read())==lines[0]['wal']
platform=jsonlines('platform.jsonl')
for target,code,diagnostic in [('i686',101,['nazo-state requires a 64-bit target']),('x86_64',0,[])]:
    rows=[r for r in platform if r['target'].startswith(target)]
    features=('default','persistence','fixed-clock')
    assert len(rows)==8 and {tuple(r['features']) for r in rows}=={s for n in range(4) for s in itertools.combinations(features,n)}
    assert all(r['exit']==code and r['errors']==diagnostic for r in rows)
cross=jsonlines('cross.jsonl')
assert {r['direction'] for r in cross}=={'production-to-candidate','candidate-to-production'}
assert all(r['file_unchanged'] and r['checkpoint_and_suffix'] and r['barrier'] and r['absolute_ms']-r['after_ms']-2<=r['ttl_ms']<=r['absolute_ms']-r['before_ms']+2 for r in cross)
assert b'4 passed; 0 failed' in blob(E+'build.log')
def ci(name):
    return json.loads(blob(E+'ci/'+name+'.json'))
for name,event in [('pr-ci','pull_request'),('push-ci','push')]:
    c=ci(name)
    assert (c['headSha'],c['event'],c['conclusion'])==(FINAL,event,'success')
    assert all(j['conclusion']=='success' for j in c['jobs'])
d=ci('directory-sync')
assert d['passed'] and all(digest(blob(FINAL+':'+p))==h for p,h in d['source_sha256'].items())
bounded=ci('bounded-write-faults')['cases']
assert len(bounded)==12 and all(c['child_status']==(-9 if c['phase'] in ('kill-partial','kill-postsync','ack') else 0) and 'RECOVERED ' in c['reopen_output'] for c in bounded)
assert all(c['passed'] for c in ci('write-faults')['cases']+ci('write-service'))
u_manifest=manifest(blob(U+'original/SHA256SUMS'))
for name in ('local-recovery.csv','local-env.json'):
    assert digest((HERE/name).read_bytes())==u_manifest['outputs/raw/'+name]
env=json.loads((HERE/'local-env.json').read_bytes())
assert env['artifacts']['candidate']==elf['u-original']['elf']
assert env['input']['large']['sha256']==lines[0]['wal']
assert len({elf[k]['text'] for k in ('u-original','measured-probe','rebuilt-probe')})==1
assert elf['measured-service']['text']==elf['rebuilt-service']['text']
hot=blob(U+'original/hot.csv')
assert digest(hot)==u_manifest['outputs/raw/hot.csv']
def pairs(data,case):
    rows=[r for r in csv.DictReader(data.decode().splitlines()) if r['case']==case]
    groups={arm:sorted([r for r in rows if r['arm']==arm],key=lambda r:int(r['round'])) for arm in ('base','candidate')}
    a,b=groups.values()
    assert len(a)==len(b)==5 and all(x['round']==y['round'] and x['position']!=y['position'] for x,y in zip(a,b))
    return a,b
def metric(a,b,key,unit):
    x,y=([int(r[key])/unit for r in arm] for arm in (a,b))
    ratios=[c/d for c,d in zip(y,x)]
    return dict(base=statistics.median(x),candidate=statistics.median(y),paired=statistics.median(ratios),range=[min(ratios),max(ratios)],lower=sum(c<d for c,d in zip(y,x)))
a,b=pairs((HERE/'local-recovery.csv').read_bytes(),'large')
assert all(int(r['checked'])==8192 for r in a+b)
result['U_original_large']={k:metric(a,b,k,u) for k,u in [('ns',1000000),('peak_kib',1024),('lifecycle_ns',1000000)]}
a,b=pairs(hot,'write')
assert all((r['reads'],r['writes'],r['checked'])==('16000','4000','256') for r in a+b)
result['U_original_write_cpu_ns_per_op']=metric(a,b,'cpu_ns',20000)
assert result['U_original_write_cpu_ns_per_op']['paired']>1.05
print(json.dumps(result,indent=2))

