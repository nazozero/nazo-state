#!/usr/bin/env python3
"""Stage 83 fixed-work Sync wire panel. Uses F's byte-exact RESP send/check."""
import argparse
from contextlib import contextmanager
import csv
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import resource
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parent
STATIC = ROOT/'base/research/75-service'
PANEL = ROOT/'panel/research/42-bounded-atomic-read/service'
sys.path[:0] = [str(STATIC), str(PANEL)]
from server_harness import frame
from service import exchange, groups

BASE = 'fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746'
CAND = 'ce9613752e4dcde5eaca050302e612e53300a7e2'
CPUS = [253,254,256,258,260]
BIN = dict(
    baseline=STATIC/'target/release/nazo-service-research',
    candidate=ROOT/'repo/target/release/nazo-state-server',
    redis=ROOT/'refs/redis-source/src/redis-server',
    valkey=ROOT/'refs/valkey-source/src/valkey-server')
BASE_CONFIG = {
    'appendonly':'yes', 'appendfsync':'always', 'no-appendfsync-on-rewrite':'no',
    'auto-aof-rewrite-percentage':'0', 'maxmemory':'0', 'maxmemory-policy':'noeviction',
    'io-threads':'1', 'hz':'20'
}
MODES = {
    'reads': [
        ('get',1,1,128,32,'throughput',262144),
        ('exists',1,1,128,32,'throughput',262144),
        ('get',64,4,8192,1,'throughput',131072),
        ('get',64,4,8192,1,'latency',131072),
        ('exists',64,4,8192,1,'throughput',131072),
        ('exists',64,4,8192,1,'latency',131072),
        ('get',4096,4,8192,1,'throughput',131072),
        ('get',4096,4,8192,1,'latency',131072),
    ],
    'sync': [
        ('replace',64,1,1024,1,'throughput',1536),
        ('replace',64,4,1024,1,'latency',1536),
        ('replace',4096,1,1024,1,'latency',1536),
        ('replace',4096,4,1024,1,'latency',1536),
    ],
}

def sha(path):
    return hashlib.file_digest(path.open('rb'),'sha256').hexdigest()

def capture(*cmd):
    return subprocess.check_output(cmd, text=True).strip()

@contextmanager
def lock():
    with open('/tmp/nazo-state-round5-timing.lock','a') as handle:
        fcntl.flock(handle,fcntl.LOCK_EX)
        yield

def connection(addr):
    s = socket.create_connection(addr,timeout=30)
    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    return s

def bulk(data):
    return b'$'+str(len(data)).encode()+b'\r\n'+data+b'\r\n'

def effective(sock, inp):
    result = {}
    for name, value in BASE_CONFIG.items():
        k = name.encode()
        v = value.encode()
        exchange(sock,inp,(frame(b'CONFIG',b'GET',k),b'*2\r\n'+bulk(k)+bulk(v)))
        result[name] = value
    return result

@contextmanager
def server(arm, data, log):
    with socket.socket() as s:
        s.bind(('127.0.0.1',0))
        addr = s.getsockname()
    prep = ['taskset','-c',str(CPUS[0]),str(BIN[arm])]
    if arm in ('baseline','candidate'):
        cmd = prep+[f'{addr[0]}:{addr[1]}','128',str(data)]
    else:
        cmd = prep+['--bind',addr[0],'--port',str(addr[1]),'--protected-mode','yes',
                    '--save','','--daemonize','no','--loglevel','warning','--dir',str(data)]
        for k,v in BASE_CONFIG.items():
            cmd += ['--'+k,v]
    with log.open('xb') as errors:
        p = subprocess.Popen(cmd,stdout=errors,stderr=errors)
        try:
            until = time.monotonic()+20
            while True:
                try:
                    with connection(addr) as s, s.makefile('rb') as r:
                        exchange(s,r,(frame(b'PING'),b'+PONG\r\n'))
                        conf = effective(s,r) if arm in ('redis','valkey') else {'mode':'Sync','shards':64}
                    break
                except (OSError,RuntimeError):
                    if p.poll() is not None or time.monotonic()>until:
                        raise
                    time.sleep(.02)
            yield addr,p,conf,cmd
        finally:
            p.terminate()
            try:
                p.wait(timeout=20)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
                raise
            want = 0 if arm in ('redis','valkey') else -15
            if p.returncode != want:
                raise RuntimeError(f'unexpected {arm} shutdown status {p.returncode}')

def size_fields(pid):
    path = Path('/proc')/str(pid)/'smaps_rollup'
    return {line.split(':',1)[0]:int(line.split()[1])
            for line in path.read_text().splitlines() if line.startswith(('Rss:','Pss:'))}

def write_reply(key, value):
    return frame(b'SET',key,value),b'+OK\r\n'

def read_reply(key, value):
    return frame(b'GET',key),bulk(value)

def prepare(address, keys, value):
    with connection(address) as s, s.makefile('rb') as r:
        for key in keys:
            exchange(s,r,write_reply(key,value))

def verify(address, keys, expected):
    with connection(address) as s, s.makefile('rb') as r:
        for key in keys:
            exchange(s,r,read_reply(key,expected[key]))

def metrics(samples):
    samples.sort()
    n = len(samples)
    return dict(samples=n,p95_ns=samples[math.ceil(n*.95)-1] if n else None,
                p99_ns=samples[math.ceil(n*.99)-1] if n else None,
                p999_ns=samples[math.ceil(n*.999)-1] if n>=100000 else None)

def plan_build(which, out):
    selected = ('baseline','candidate') if which=='reads' else tuple(BIN)
    source = {}
    for s, path in [('candidate',ROOT/'repo'),('baseline',ROOT/'base'),('panel',ROOT/'panel')]:
        source[s] = dict(commit=capture('git','-C',str(path),'rev-parse','HEAD'),
                         status=capture('git','-C',str(path),'status','--porcelain'))
        if source[s]['status']:
            raise RuntimeError(source[s])
    assert source['candidate']['commit']==CAND and source['baseline']['commit']==BASE
    assert set(CPUS) <= os.sched_getaffinity(0)
    if which == 'sync':
        refs=ROOT/'refs/reference-build.json'
        receipts=json.loads(refs.read_text())['servers']
        pins=json.loads((ROOT/'repo/acceptance/versions.json').read_text())
        for a in ('redis','valkey'):
            receipt=receipts[a]
            assert receipt['commit']==pins[a]['commit'] and receipt['binary_sha256']==sha(BIN[a])
            assert all(sha(BIN[a].parents[1]/p)==h for p,h in receipt['tracked_sha256'].items())
            source[a]={k:receipt[k] for k in ('commit','source_tree','argv','cc_version','version','binary_sha256')}
        source['references_receipt_sha256']=sha(refs)
    records = []
    for case_id, row in enumerate(MODES[which]):
        work,value,clients,keys,depth,mode,ops=row
        for rep in range(5):
            if len(selected)==2:
                order=selected if (rep+case_id)%2==0 else selected[::-1]
            else:
                bases=[[0,1,3,2],[1,2,0,3],[2,3,1,0],[3,0,2,1],[0,1,3,2]]
                order=[selected[(x+case_id)%4] for x in bases[rep]]
            for position,arm in enumerate(order):
                records.append(dict(id=f'{which}-{case_id}-{rep}-{arm}',cell=case_id,rep=rep,
                    position=position,arm=arm,work=work,value=value,clients=clients,key_count=keys,
                    depth=depth,pass_name=mode,ops=ops))
    receipt = dict(schema='stage83-sync-fixed-work-v1',source=source,mode=which,rows=records,
        files={str(p.relative_to(ROOT)):sha(p) for p in [Path(__file__).resolve(),
            STATIC/'server_harness.py',PANEL/'service.py',ROOT/'repo/Cargo.lock',
            ROOT/'repo/acceptance/Cargo.lock',ROOT/'repo/acceptance/criteria.json',
            ROOT/'repo/docs/convergence/source-manifest.json',STATIC/'Cargo.lock']},
        binaries={a:dict(path=str(BIN[a]),sha256=sha(BIN[a])) for a in selected},
        preregistered_utc=time.strftime('%FT%TZ',time.gmtime()),cpus=CPUS,
        python=sys.version,clock_resolution_s=time.clock_getres(time.CLOCK_PROCESS_CPUTIME_ID),
        os=platform.uname()._asdict(),cpu_model=next(l for l in Path('/proc/cpuinfo').read_text().splitlines() if l.startswith('model name')),
        cpu_affinity=sorted(os.sched_getaffinity(0)),quota=Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us').read_text().strip(),
        period=Path('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us').read_text().strip(),
        topology={c:[Path(f'/sys/devices/system/cpu/cpu{c}/topology/{n}').read_text().strip() for n in ['core_id','thread_siblings_list']] for c in CPUS},
        filesystem=capture('findmnt','-no','FSTYPE,SOURCE,OPTIONS','-T',str(out.parent)),
        filesystem_tmp=capture('findmnt','-no','FSTYPE,SOURCE,OPTIONS','-T',str(ROOT)),
        config=BASE_CONFIG,seeding='Reads reuse one copied quiescent durable seed image per arm/keycount/payload. Fresh daemon per row. Seed creation excluded from per-round lifecycle; per-round copy counted. Writes populate fresh live servers.',qualification='Guest affinity. Host exclusive allocation and quota ancestors unknown. Closed-loop wire complete send/decode; no producer queue.')
    with out.open('x') as f:
        json.dump(receipt,f,indent=2)
        f.write('\n')

def measure(address,pid,row,keys,value):
    n = row['clients']
    write = row['work']=='replace'
    depth = row['depth']
    target = row['ops']//n
    assert target%depth==0
    expected = {k:value for k in keys}
    width = row['value']
    latency = row['pass_name']=='latency'
    go = threading.Event()
    ready = threading.Barrier(n+1)
    stop = threading.Event()
    results = []
    errors = []
    nkey = len(keys)//n
    base_scope = os.sched_getaffinity(0)

    def run_worker(index):
        try:
            os.sched_setaffinity(0,{CPUS[index+1]})
            owned = keys[index::n]
            samples = []
            if not write:
                if row['key_count']==128:
                    # F plans cycle 62 alternating positive/negative templates exactly.
                    get = row['work']=='get'
                    temp = []
                    for i in range(62):
                        x = (i*19)%128
                        k = keys[x]
                        if get:
                            temp.append((frame(b'GET',k),bulk(value) if x%2==0 else b'$-1\r\n'))
                        else:
                            temp.append((frame(b'EXISTS',k),b':1\r\n' if x%2==0 else b':0\r\n'))
                else:
                    if row['work']=='get':
                        temp = [read_reply(k,value) for k in owned]
                    else:
                        temp = [(frame(b'EXISTS',k),b':1\r\n') for k in owned]
                txn = groups(temp,depth) if depth!=1 else temp
            with connection(address) as s, s.makefile('rb') as r:
                if not write:
                    for i in range(min(64,len(txn))):
                        exchange(s,r,txn[i])
                ready.wait(120)
                go.wait(120)
                if write:
                    for i in range(target):
                        k=owned[(i*17)%nkey]
                        raw=i.to_bytes(8,'little')+bytes([index])+(b'b'*(width-9))
                        request=write_reply(k,raw)
                        if latency:
                            sent=time.perf_counter_ns()
                        exchange(s,r,request)
                        if latency:
                            samples.append(time.perf_counter_ns()-sent)
                        expected[k]=raw
                elif latency:
                    for i in range(target//depth):
                        request=txn[i%len(txn)]
                        sent=time.perf_counter_ns()
                        exchange(s,r,request)
                        samples.append(time.perf_counter_ns()-sent)
                else:
                    for i in range(target//depth):
                        exchange(s,r,txn[i%len(txn)])
            results.append((target,samples))
        except BaseException as e:
            errors.append(repr(e))
            ready.abort()

    workers=[threading.Thread(target=run_worker,args=(i,)) for i in range(n)]
    for t in workers:
        t.start()
    ready.wait(120)
    peak={}
    snapshots=0
    def snapshot():
        nonlocal snapshots
        sets={'server':size_fields(pid),'client':size_fields(os.getpid())}
        sets['combined']={k:sets['server'][k]+sets['client'][k] for k in ['Rss','Pss']}
        for label,values in sets.items():
            for k,v in values.items():
                a=f'{label}_{k.lower()}_kib'
                peak[a]=max(peak.get(a,0),v)
        snapshots+=1
    snapshot()
    sampler = threading.Thread(target=lambda: [snapshot() for _ in iter(lambda:stop.wait(.1),True)])
    sampler.start()
    cpu_clock=(~pid << 3)|2
    srv0=time.clock_gettime_ns(cpu_clock)
    cli0=time.process_time_ns()
    start=time.perf_counter_ns()
    go.set()
    for t in workers:
        t.join()
    elapsed=time.perf_counter_ns()-start
    cli=time.process_time_ns()-cli0
    srv=time.clock_gettime_ns(cpu_clock)-srv0
    stop.set()
    sampler.join()
    snapshot()
    assert not errors and sum(x for x,_ in results)==row['ops'],errors
    samples=[v for _, ss in results for v in ss]
    assert len(samples)==(row['ops']//depth if latency else 0)
    assert os.sched_getaffinity(0)==base_scope
    return dict(elapsed_ns=elapsed,server_cpu_ns=srv,client_cpu_ns=cli,
                combined_cpu_ns=srv+cli,throughput=row['ops']*1e9/elapsed,
                metrics=metrics(samples),memory=peak,memory_observations=snapshots,
                errors=0,completed=row['ops']),expected

def seed(arm, keys, value, name):
    identity=f'{arm}-{len(keys)}-{len(value)}'
    root=ROOT/'preseed'/identity
    if not root.exists():
        root.mkdir()
        with server(arm,root,ROOT/'preseed'/(identity+'.log')) as (addr,_,__,___):
            prepare(addr,keys,value)
    if name is None:
        return
    for file in root.iterdir():
        if file.is_file():
            shutil.copyfile(file,name/file.name)
        else:
            shutil.copytree(file,name/file.name)

def run(plan_path,out):
    p=json.loads(plan_path.read_text())
    ph=sha(plan_path)
    os.sched_setaffinity(0,{CPUS[-1]})
    for name,digest in p['files'].items():
        assert sha(ROOT/name)==digest
    for a in p['binaries']:
        assert sha(BIN[a])==p['binaries'][a]['sha256']
    attempt=out.parent/(out.stem+'-attempts')
    attempt.mkdir()
    with out.open('x') as records:
        for row in p['rows']:
            with lock():
                assert sha(plan_path)==ph
                assert sha(BIN[row['arm']])==p['binaries'][row['arm']]['sha256']
                name=row['id']
                row=row|dict(plan_sha256=ph,elf_sha256=p['binaries'][row['arm']]['sha256'])
                keys=([f'k{i:03d}'.encode() for i in range(128)] if row['key_count']==128
                    else [f'k{i:015d}'.encode() for i in range(row['key_count'])])
                value=b'v'*row['value']
                if row['work']!='replace':
                    seed(row['arm'],keys if row['key_count']!=128 else keys[::2],value,None)
                start=time.perf_counter_ns()
                c0=time.process_time_ns()
                r0=resource.getrusage(resource.RUSAGE_CHILDREN)
                try:
                    with tempfile.TemporaryDirectory(prefix=name,dir=ROOT/'wal') as tmp:
                        data=Path(tmp)
                        if row['work']!='replace':
                            seed(row['arm'],keys if row['key_count']!=128 else keys[::2],value,data)
                        with server(row['arm'],data,attempt/(name+'.log')) as (a,srv,conf,cmd):
                            if row['work']=='replace':
                                prepare(a,keys,value)
                            result,expected=measure(a,srv.pid,row,keys,value)
                            state=expected if row['key_count']!=128 else {k:expected[k] for k in keys[::2]}
                            verify(a,state,state)
                            result.update(config=conf,server_argv=cmd,live_oracle_keys=len(state))
                        if row['work']=='replace':
                            with server(row['arm'],data,attempt/(name+'-reopen.log')) as (a,srv,conf,cmd):
                                verify(a,state,state)
                            result.update(reopen_oracle_keys=len(state),reopen='quiescent signal shutdown and reopen')
                        result['disk_file_bytes']=sum(p.stat().st_size for p in data.rglob('*') if p.is_file())
                    r1=resource.getrusage(resource.RUSAGE_CHILDREN)
                    client_lifecycle=time.process_time_ns()-c0
                    server_lifecycle=round((r1.ru_utime+r1.ru_stime-r0.ru_utime-r0.ru_stime)*1e9)
                    row.update(result,status='recorded',client_lifecycle_cpu_ns=client_lifecycle,
                               server_lifecycle_cpu_ns=server_lifecycle,total_lifecycle_cpu_ns=client_lifecycle+server_lifecycle,
                               lifecycle_wall_ns=time.perf_counter_ns()-start)
                except BaseException as e:
                    row.update(status='failed',failure=repr(e))
                print(json.dumps(row),file=records,flush=True)
                print(name,row['status'],row.get('failure',round(row.get('throughput',0))),flush=True)
                if row['status']=='failed':
                    raise RuntimeError(row['failure'])

if __name__=='__main__':
    a=argparse.ArgumentParser()
    a.add_argument('cmd',choices=['plan','run'])
    a.add_argument('--which',choices=MODES)
    a.add_argument('--plan',type=Path,required=True)
    a.add_argument('--output',type=Path)
    args=a.parse_args()
    if args.cmd=='plan':
        plan_build(args.which,args.plan)
    else:
        run(args.plan,args.output)

