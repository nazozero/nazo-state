#!/usr/bin/env python3
"""Sequential, counterbalanced open-load panel. BINARY is the patched acceptance-open."""
import argparse,csv,gzip,json,os,subprocess,time
from pathlib import Path
P=argparse.ArgumentParser()
P.add_argument("--binary",required=True,type=Path)
P.add_argument("--out",type=Path,required=True)
P.add_argument("--soak-seconds",type=int,default=60)
P.add_argument("--repetitions",type=int,default=2)
P.add_argument("--cpus",default="1,2,3,4")
P.add_argument("--aux",default="0")
P.add_argument("--section",choices=["all","panel","soak","trace","official"],default="all")
a=P.parse_args(); a.out.mkdir(parents=True,exist_ok=True)
binary=a.binary.resolve(); cpus=a.cpus.split(',')
def proc(label,eng,rep,work,keys=8192,workers=4,rate=50000,duration=2100,**opts):
    runid=f"{label}-{rep}-{eng}"; path=a.out/(runid+'.json.gz')
    if path.exists():
        with gzip.open(path,'rt') as f:v=json.load(f)
        if not v['semantic_checks_pass']:raise RuntimeError(runid)
        return
    base=dict(engine=eng,work=work,keys=keys,shards=64,workers=workers,rate=rate,
              duration_ms=duration,warmup_ms=130,worker_cpus=','.join(cpus[:workers]),
              background_cpu=a.aux,value_bytes=64,arm_lead_ms=175,window_ms=1000,
              seed=5573589319906701683+rep)
    base.update(opts)
    argv=[str(binary)]
    for k,v in base.items():argv+=['--'+k.replace('_','-'),str(v)]
    with (a.out/'commands.jsonl').open('a') as f:print(json.dumps({'id':runid,'argv':argv,'time_unix_s':time.time(),'CAUSAL_WARM_FENCE':'1','CAUSAL_AUX':a.aux,'U51_AUTO':os.getenv('U51_AUTO')}),file=f)
    p=subprocess.run(argv,capture_output=True,env=dict(os.environ,CAUSAL_WARM_FENCE='1',CAUSAL_AUX=a.aux))
    if p.returncode:raise RuntimeError((runid,p.returncode,p.stderr.decode(),p.stdout[:500]))
    v=json.loads(p.stdout)
    tmp=path.with_suffix('.tmp')
    with gzip.open(tmp,'wb',compresslevel=3) as f:f.write(p.stdout)
    tmp.replace(path)
    if not v['semantic_checks_pass']:raise RuntimeError((runid,'oracle',v['metrics']['first_error']))
    print(runid,'cpu bracket',v['cpu_accounting_qualified'],'resident',v['resident_before_validation'],flush=True)
def panel():
    for i in range(a.repetitions):
        for w, label, kwargs in [
            ('read','uniform',{}),
            ('read','hot-read',dict(hot_percent=95)),
            ('hotwrite','hot-write',dict(hot_percent=95)),
            ('hotwrite','hot-write-single',dict(hot_percent=95,workers=1,keys=1024)),
            ('renew','renew-hot',dict(hot_percent=95,ttl_ms=60000)),
            ('expiry','burst-manual',dict(ttl_ms=400,maintenance_ms=100)),
            ('expiry','burst-passive',dict(ttl_ms=400,maintenance_ms=0)),
            ('expiry','sparse',dict(ttl_ms=400,ttl_percent=1,maintenance_ms=100)),
            ('expiry','staggered',dict(ttl_ms=400,spread_ms=900,maintenance_ms=100)),
            ('expiry','large-burst',dict(keys=65536,ttl_ms=400,maintenance_ms=100,arm_lead_ms=450)),
        ]:
            order=('nazo','kevy') if i%2==0 else ('kevy','nazo')
            for eng in order:proc(label,eng,i,w,**kwargs)
        for workers in (1,4):
            proc('pacer-'+str(workers),'noop',i,'read',workers=workers)
def soak():
    duration=a.soak_seconds*1000
    for e in ('kevy','nazo'):
        # One instance per engine; distribute expirations across 80% of the run.
        proc('soak',e,0,'expiry',duration=duration,keys=65536,ttl_ms=2000,
            spread_ms=int(duration*0.8),maintenance_ms=100,arm_lead_ms=450,
            window_ms=max(1000,duration//12),rate=20000)
def trace():
    for eng in ('noop','nazo','kevy'):
        trace_path=(a.out/(eng+'.trace.csv')).resolve()
        proc('trace',eng,0,'expiry',duration=270,rate=20000,keys=8192,ttl_ms=110,
            maintenance_ms=100,trace_file=trace_path,trace_max_records=10000)
        if trace_path.exists():
            with gzip.open(str(trace_path)+'.gz','wb') as f:f.write(trace_path.read_bytes())
            trace_path.unlink()
if a.section in ('all','panel'):panel()
if a.section in ('all','soak'):soak()
if a.section in ('all','trace'):trace()

if a.section=='official':
    # Automatic reaping is a separate deployment. Process CPU includes its thread.
    # Pure hot renewal pre-arms all keys on both engines using official-open.
    for i in range(a.repetitions):
        for keys in (8192,65536):
            for auto in ([True,False] if i==0 else [False,True]):
                label=('official-auto-' if auto else 'official-manual-')+str(keys)
                if auto:os.environ['U51_AUTO']='1'
                else:os.environ.pop('U51_AUTO',None)
                proc(label,'kevy',i,'expiry',keys=keys,maintenance_ms=0 if auto else 100,ttl_ms=400,arm_lead_ms=450)
        os.environ.pop('U51_AUTO',None)
        for eng in (('nazo','kevy') if i==0 else ('kevy','nazo')):
            proc('renew-prearmed',eng,i,'renew',ttl_ms=60_000,hot_percent=95)
            proc('hot-write-1w-same-keys',eng,i,'hotwrite',keys=8192,workers=1,hot_percent=95)
