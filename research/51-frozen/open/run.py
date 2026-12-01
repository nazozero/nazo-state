"""Compare verified loopback 80/20 arrivals at fixed rates on one runner per mode."""
import argparse
import contextlib
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile
import time
import traceback

def digest(path):
    return hashlib.file_digest(Path(path).open('rb'), 'sha256').hexdigest()

def save(path, data):
    with path.open('x') as stream:
        json.dump(data, stream, separators=(',',':'))
        stream.write('\n')

def cpu_children():
    ru = resource.getrusage(resource.RUSAGE_CHILDREN)
    return ru.ru_utime + ru.ru_stime

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for flag in ['candidate','load','ref','source','out']:
        p.add_argument('--'+flag,type=Path,required=True)
    p.add_argument('--mode',choices=['memory','sync'],required=True)
    a=p.parse_args()
    sys.path.insert(0,str(a.source.resolve()/'round77'))
    import study
    a.out.mkdir(parents=True,exist_ok=False)
    refs=json.loads((a.ref/'reference-build.json').read_text())['servers']
    bins={'nazo':a.candidate.resolve()}
    for engine in ['redis','valkey']:
        binary=Path(refs[engine]['binary'])
        assert digest(binary)==refs[engine]['binary_sha256']
        bins[engine]=binary
    assert digest(a.source/'src/bin/service-load.rs')==digest(Path(__file__).with_name('service-load.rs'))
    assert len(os.sched_getaffinity(0))>=4
    cpus=sorted(os.sched_getaffinity(0))[:4]
    os.sched_setaffinity(0,cpus)
    rates=[20000,60000,120000,240000] if a.mode=='memory' else [250,2000,8000]
    seconds=6
    engines=list(bins)
    rows=[]
    for rep in range(5):
        for rate in rates if rep%2==0 else reversed(rates):
            perm=engines[rep%3:]+engines[:rep%3]
            for engine in perm if rep%2==0 else reversed(perm):
                rows.append(dict(rep=rep,rate=rate,engine=engine))
    save(a.out/'plan.json',dict(candidate='ce9613752e4dcde5eaca050302e612e53300a7e2',
        seconds=seconds,mode=a.mode,active=4,idle=0,keys=8192,payload_B=64,rows=rows,
        resources=cpus,argv=sys.argv,source_sha256={str(f):digest(f) for f in [*bins.values(),a.load,a.source/'server_harness.py',a.source/'round77/study.py',Path(__file__)]},
        roles=['read','write'],pairing='same mode/rep/rate; compare costs and tails only for identical completed work (both zero drops); retain other rows as saturation observations',
        boundaries='TCP wall from pre-send to payload validation. Reactor/command/fsync timing unknown. CPU includes client producer; report generator separately. Per-role P99.9 >=100000. No elapsed-time maximum-capacity interpretation.'))
    def snapshot(conn):
        h=hashlib.sha256()
        for start in range(0,8192,64):
            keys=[i.to_bytes(8,'little')+bytes([0x5c])*(i%25) for i in range(start,start+64)]
            conn[0].sendall(b''.join(study.frame(b'GET',k) for k in keys))
            for i in range(start,start+64):
                v=study.read(conn[1]); assert len(v)==64 and v[1:9]==i.to_bytes(8,'little')
                h.update(v)
        return h.hexdigest()
    for row in rows:
        label='{rep:02d}-{rate}-{engine}'.format(**row)
        engine=row['engine']
        dest=a.out/label
        dest.mkdir()
        save(dest/'attempt.json',dict(**row,unix_ns=time.time_ns()))
        try:
            with open(study.LOCK,'a') as lock,tempfile.TemporaryDirectory() as temp:
                fcntl.flock(lock,fcntl.LOCK_EX)
                sync=a.mode=='sync'
                wall=time.monotonic_ns(); controller=time.process_time_ns(); child=cpu_children()
                with study.server(engine,bins[engine],cpus[0],512,sync=sync,directory=temp) as (addr,svc):
                    actual=digest('/proc/%d/exe'%svc.pid);assert actual==digest(bins[engine])
                    with study.connection(addr) as conn:
                        config={}
                        if engine!='nazo':
                            for key in ['appendonly','appendfsync','save','maxmemory-policy','auto-aof-rewrite-percentage','io-threads']:
                                config[key]=study.command(conn,b'CONFIG',b'GET',key.encode())[1].decode()
                            assert config['appendonly']==('yes' if sync else 'no') and (not sync or config['appendfsync']=='always')
                    caddr='%s:%d'%addr
                    worker_cpus=','.join(map(str,cpus[2:]*2))
                    command=[str(a.load.resolve()),caddr,str(svc.pid),'mix','64',str(row['rate']),str(1000*seconds),str(cpus[1]),worker_cpus,str(0x7700+row['rep'])]
                    samples=[]
                    with (dest/'stdout.json').open('xb') as out,(dest/'stderr.txt').open('xb') as err:
                        with subprocess.Popen(command,stdout=out,stderr=err) as load:
                            started=time.monotonic()
                            try:
                                while load.poll() is None:
                                    if time.monotonic()-started>300:
                                        raise TimeoutError('driver exceeded 300s')
                                    try: samples.append(dict(time_ns=time.monotonic_ns(),service=study.resources(svc.pid),client=study.resources(load.pid)))
                                    except (ProcessLookupError,FileNotFoundError): pass
                                    time.sleep(.25)
                            finally:
                                if load.poll() is None: load.kill();load.wait()
                            assert load.returncode==0,load.returncode
                    data=json.loads((dest/'stdout.json').read_bytes())
                    assert data['completed']+data['dropped']==data['offered']==row['rate']*seconds and data['oracle_keys']==8192 and data['errors']==0
                    for role in data['roles'].values():
                        for h in role: assert sum(n for _,n in h['bins'])==h['count']
                    state=None
                    if sync:
                        with study.connection(addr) as conn: state=snapshot(conn)
                service_and_client_lifecycle_s=cpu_children()-child
                if sync:
                    with study.server(engine,bins[engine],cpus[0],512,sync=True,directory=temp) as (addr,_):
                        with study.connection(addr) as conn: assert state==snapshot(conn)
                save(dest/'receipt.json',dict(status='passed',argv=command,server_elf=actual,settings=config,mode=a.mode,clean_reopen=state,
                    samples_kib=samples,ticks_per_sec=os.sysconf('SC_CLK_TCK'),lifecycle_server_client_s=service_and_client_lifecycle_s,
                    children_including_reopen_s=cpu_children()-child,controller_cpu_s=(time.process_time_ns()-controller)/1e9,lifecycle_including_reopen_ns=time.monotonic_ns()-wall))
                raw=dest/'stdout.json'
                with gzip.open(str(raw)+'.gz','wb') as out: out.write(raw.read_bytes())
                raw.unlink()
        except Exception:
            (dest/'failure.txt').write_text(traceback.format_exc())
        print(label,('retained failure' if (dest/'failure.txt').exists() else 'recorded'),flush=True)
    if list(a.out.glob('*/failure.txt')): sys.exit(1)

if __name__=='__main__':
    main()
