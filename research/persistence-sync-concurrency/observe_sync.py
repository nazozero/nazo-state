#!/usr/bin/env python3
"""Apply #64's real-sync counter to the exact, already-built screening ELFs."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import time

def sha(p): return hashlib.sha256(Path(p).read_bytes()).hexdigest()

def main():
    p=argparse.ArgumentParser()
    p.add_argument('--baseline',type=Path,required=True)
    p.add_argument('--candidate',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();a.out=a.out.resolve();a.out.mkdir(parents=True,exist_ok=False)
    source=Path(__file__).with_name('sync_probe.c');library=a.out/'sync_probe.so'
    with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        subprocess.run(['cc','-shared','-fPIC','-O2','-std=c11','-Wall','-Wextra','-Werror',str(source),'-ldl','-o',str(library)],check=True)
    identity={'source_sha256':sha(source),'runner_sha256':sha(__file__),'library_sha256':sha(library),
              'elfs':{'baseline':sha(a.baseline),'candidate':sha(a.candidate)},
              'scope':'same ELF, separate instrumented pass, exact process CPU clock endpoints; syscall wall overlap is not an elapsed-time percentage'}
    (a.out/'identity.json').write_text(json.dumps(identity,indent=2))
    plan=[(r,e,4,4096) for r in range(3) for e in ['baseline','candidate']]+[(0,e,1,64) for e in ['baseline','candidate']]
    random.Random(490064).shuffle(plan)
    (a.out/'plan.json').write_text(json.dumps(plan,indent=2))
    rows=[]
    for r,e,t,size in plan:
        folder=a.out/f'r{r}-{e}-t{t}-s{size}';folder.mkdir()
        counter=folder/'counter.bin';counter.write_bytes(bytes(4096));events=folder/'events.txt';events.touch()
        binary=a.baseline if e=='baseline' else a.candidate
        command=['taskset','-c',','.join(map(str,sorted(os.sched_getaffinity(0))[:4])),str(binary),
                 '--engine','nazo','--workload','changing_write','--mode','durable','--pass','throughput',
                 '--threads',str(t),'--payload',str(size),'--keys','1024','--shards','256','--seconds','3',
                 '--warmup','0.25','--seed',str(0x42F10000+r),'--directory',str(folder/'data')]
        env=dict(os.environ,LD_PRELOAD=str(library),NAZO_SYNC_COUNTER=str(counter),NAZO_SYNC_EVENTS=str(events))
        receipt={'argv':command,'engine':e,'rep':r,'threads':t,'payload':size}
        with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            receipt['start_ns']=time.time_ns()
            proc=subprocess.run(command,env=env,text=True,capture_output=True,timeout=180)
            receipt['end_ns']=time.time_ns();receipt['returncode']=proc.returncode
        (folder/'stdout.json').write_text(proc.stdout);(folder/'stderr.txt').write_text(proc.stderr)
        (folder/'receipt.json').write_text(json.dumps(receipt,indent=2))
        if proc.returncode: raise RuntimeError('diagnostic failed; no retry')
        value=json.loads(proc.stdout)['result'];m=value['measurement']
        assert value['oracle']['passed'] and value['clean_reopen_oracle']['passed']
        records=[list(map(int,line.split())) for line in events.read_text().splitlines()]
        before=[line for line in records if line[1]==m['process_cpu_before_ns']]
        after=[line for line in records if line[1]==m['process_cpu_after_ns']]
        assert len(before)==len(after)==1
        delta=[b-a for a,b in zip(before[0][2:],after[0][2:])]
        assert delta[4:]==[0,0] and delta[0]>0
        row={**receipt,'operations':m['operations'],'fdatasync':delta[0],'fsync':delta[1],
             'syncs_per_operation':(delta[0]+delta[1])/m['operations'],
             'sum_sync_wall_ns':delta[2]+delta[3],'window_ns':m['process_cpu_wall_window_ns'],
             'mean_sync_in_flight':(delta[2]+delta[3])/m['process_cpu_wall_window_ns'],
             'instrumented_ops_s':m['operations_per_second']}
        rows.append(row);(folder/'summary.json').write_text(json.dumps(row,indent=2))
        print(json.dumps(row),flush=True)
    (a.out/'rows.json').write_text(json.dumps(rows,indent=2))

if __name__=='__main__': main()
