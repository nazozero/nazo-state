#!/usr/bin/env python3
"""Inherited fault invariants through the new execution boundary, not a full matrix."""
import argparse,contextlib,fcntl,hashlib,importlib.util,json,os,socket,sys,tempfile,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round78'))
import check as old
r=old.r
def env_for(arm,args,*unused):
    return os.environ|dict(NAZO81_EXECUTION=arm,NAZO81_TRACE_BUSY='1')
old.s.env_for=env_for
original_server=r.server
traces=[]
@contextlib.contextmanager
def traced_server(*args,**kwargs):
    with tempfile.TemporaryDirectory() as root:
        log=Path(root)/'service.log'
        with original_server(*args,**kwargs,log_path=log) as value:
            yield value
        traces.extend(line.split(',',2)[1:] for line in log.read_text().splitlines() if line.startswith('try_read_busy,'))
r.server=traced_server

def main():
    p=argparse.ArgumentParser()
    for x in ('candidate','preload','output'):p.add_argument('--'+x,type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    p.add_argument('--panel',choices=['gate','semantic'],required=True);p.add_argument('--rounds',type=int,default=3)
    a=p.parse_args();a.saturate=True;os.sched_setaffinity(0,{a.client})
    with open(r.LOCK,'a') as lock,a.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        if a.panel=='semantic':
            row=old.semantic(a)
            print(json.dumps(row),file=out,flush=True)
        else:
            for rep in range(a.rounds):
                for arm in (('inline','isolated') if rep%2==0 else ('isolated','inline')):
                    for fail in (0,1):
                        traces.clear()
                        row=old.controlled(a,arm,rep,fail)
                        if arm=='inline':assert row['independent_reads_before_release']==0
                        else:assert row['independent_reads_before_release']>0
                        if fail:assert row['recovered_busy']=="b'1'",row
                        busy=sorted(set(key for stamp,key in traces if int(stamp)<row['held_until_ns']))
                        if arm=='isolated':
                            missing={f'cold:{i}' for i in range(32)}-set(row['before_release'])
                            assert missing<=set(busy),(missing,busy)
                            assert 'busy' in busy
                        row['actual_try_read_busy_keys_before_release']=busy
                        print(json.dumps(row|dict(binary_sha256=hashlib.sha256(a.candidate.read_bytes()).hexdigest())),file=out,flush=True)
                        print(arm,rep,fail,row['independent_reads_before_release'],flush=True)
if __name__=='__main__':main()
