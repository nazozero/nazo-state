#!/usr/bin/env python3
"""Author semantic smoke with a separate Python trace/state oracle; no timing retained."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

HERE=Path(__file__).resolve().parent
REPO=HERE.parents[2]
MASK=(1<<64)-1
STEP=0x9e3779b97f4a7c15
PRIME=0x100000001b3
OFFSET=0xcbf29ce484222325

def mix(z):
    z=((z^(z>>30))*0xbf58476d1ce4e5b9)&MASK
    z=((z^(z>>27))*0x94d049bb133111eb)&MASK
    return (z^(z>>31))&MASK
class Rng:
    def __init__(self,seed):self.state=mix(seed&MASK)
    def next(self):
        self.state=(self.state+STEP)&MASK
        return mix(self.state)
    def index(self,c):
        hot=c['hot'] and self.next()%10!=0
        return self.next()%(min(c['hot_keys'],c['keys'])if hot else c['keys'])
def payload(index,width):
    result=bytearray((131*index+17*j+(index>>8))%256 for j in range(width))
    result[2:10]=index.to_bytes(8,'little')
    return bytes(result)
def fnv(state,values):
    for value in values:state=((state^value)*PRIME)&MASK
    return state

def oracle(c,ops,offset,written):
    workers=[];total=0
    for worker in range(c['threads']):
        seed=(c['seed']+offset+worker*STEP)&MASK
        keys=Rng(seed);choices=Rng(seed^0x7265616477726974)
        checksum=reads=writes=0;trace=OFFSET
        for _ in range(ops):
            key=keys.index(c);coin=choices.next()&1
            write=c['workload']=='write' or c['workload']=='mixed50' and coin==1
            trace=fnv(trace,[key,int(write)])
            if write:written.add(key);writes+=1
            else:
                v=payload(key,c['payload'])
                checksum=(checksum+len(v)+v[0]+v[-1])&MASK;reads+=1
        total=(total+checksum)&MASK
        workers.append(dict(worker=worker,expected_checksum=checksum,reads=reads,writes=writes,trace_digest=trace,attempted=ops))
    return dict(workers=workers,expected_checksum=total)
def state_oracle(c,written):
    digest=OFFSET
    for index in range(c['keys']):
        key=b'nazo-key'+index.to_bytes(8,'little')
        v=bytearray(payload(index,c['payload']))
        if index not in written:v[1]^=128
        digest=fnv(digest,key+v)
    return dict(keys_checked=c['keys'],bytes_per_key=c['payload'],all_bytes_equal=True,
                resident_len=c['keys'],written_keys=len(written),state_digest=digest)
def validate(report):
    c=report['config'];written=set()
    warm=oracle(c,report['warmup_ops_per_worker'],0xabcdef,written)
    measured=oracle(c,report['ops_per_worker'],0,written)
    state=state_oracle(c,written)
    v=report['validation'];m=report['measurement']
    assert warm==v['shadow_warmup']
    assert measured==v['shadow_measured']
    assert m['checksum']==measured['expected_checksum'] and m['errors']==0
    assert m['attempted_operations']==report['ops_per_worker']*c['threads']
    assert m['successful_operations']==m['attempted_operations']
    assert len(m['workers'])==len(measured['workers'])
    for a,b in zip(m['workers'],measured['workers']):
        assert a['worker']==b['worker'] and a['checksum']==b['expected_checksum'] and a['errors']==0
    if report['warmup_ops_per_worker']:
        assert v['warmup']['checksum']==warm['expected_checksum'] and v['warmup']['errors']==0
        for a,b in zip(v['warmup']['workers'],warm['workers']):
            assert a['worker']==b['worker'] and a['checksum']==b['expected_checksum'] and a['errors']==0
    assert {k:v['final_state'][k]for k in state}==state
    assert v['warmup_shadow_matches'] and v['measured_shadow_matches']
    return dict(shadow=measured,warmup_shadow=warm,final_state=state)
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--engines',default='baseline,box-direct,arena-direct,direct-native,grouped-swiss,kevy')
    a=p.parse_args()
    if a.output.exists():raise SystemExit('refusing to replace smoke evidence')
    import importlib.util
    spec=importlib.util.spec_from_file_location('external_matrix',HERE/'external_matrix.py')
    matrix=importlib.util.module_from_spec(spec);spec.loader.exec_module(matrix)
    before=matrix.sources()
    before[str(Path(__file__).relative_to(REPO))]=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    binary_before=hashlib.sha256(a.binary.read_bytes()).hexdigest()
    cases=[]
    for engine in a.engines.split(','):
        for workers in [1,4]:
            for work in ['read','mixed50','write','ttl_read']:
                for distribution in ['uniform','hot']:
                    env=dict(os.environ,ISSUE42_VARIANT=engine,ISSUE42_OPS='256',ISSUE42_WARMUP_OPS='64',ISSUE42_LATENCY='0')
                    cmd=[str(a.binary),'--engine','kevy'if engine=='kevy'else'nazo','--workload',work,
                        '--mode','memory','--threads',str(workers),'--keys','128','--shards','16','--payload','64',
                        '--distribution',distribution,'--hot-keys','8','--seed','20261129','--maintenance-ms','0']
                    r=subprocess.run(cmd,cwd=REPO,env=env,capture_output=True,text=True)
                    if r.returncode:raise SystemExit(r.stderr)
                    report=json.loads(r.stdout);check=validate(report)
                    cases.append(dict(engine=engine,threads=workers,workload=work,distribution=distribution,
                                      measured_ops=256*workers,warmup_ops=64*workers,
                                      oracle_sha256=hashlib.sha256(json.dumps(check,sort_keys=True).encode()).hexdigest(),passed=True))
    after=matrix.sources()
    after[str(Path(__file__).relative_to(REPO))]=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    assert before==after, 'sources changed during smoke'
    assert binary_before==hashlib.sha256(a.binary.read_bytes()).hexdigest(), 'binary changed during smoke'
    result=dict(schema=2,scope='author semantic smoke; separate Python oracle; timing deliberately not retained',
                actual_binary_sha256=binary_before,sources_sha256=before,sources_unchanged=True,
                cases=cases,all_passed=True)
    a.output.write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(dict(cases=len(cases),all_passed=True,output=str(a.output))))
if __name__=='__main__':main()
