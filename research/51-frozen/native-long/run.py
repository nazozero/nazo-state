#!/usr/bin/env python3
"""Pin one native instance and independently sample the complete process tree's CPU/RSS/PSS."""
import argparse
import hashlib
import json
import os
import platform
import resource
import statistics
import subprocess
import sys
import time
from pathlib import Path

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def sample(pid):
    root=Path('/proc')/str(pid)
    st=(root/'stat').read_text().rsplit(')',1)[1].split()
    rows={line.split()[0]:int(line.split()[1]) for line in (root/'smaps_rollup').read_text().splitlines()
          if line.startswith(('Rss:','Pss:'))}
    return dict(mono_ns=time.monotonic_ns(),unix_ns=time.time_ns(),pid=pid,start_ticks=int(st[19]),
                user_ticks=int(st[11]),system_ticks=int(st[12]),threads=int(st[17]),
                rss_KiB=rows['Rss:'],pss_KiB=rows['Pss:'])

def main():
    p=argparse.ArgumentParser()
    p.add_argument('--bin',required=True,type=Path)
    p.add_argument('--out',required=True,type=Path)
    p.add_argument('--minutes',choices=(1,60),type=int,required=True)
    args=p.parse_args()
    out=args.out;out.mkdir(parents=True,exist_ok=False)
    allowed=sorted(os.sched_getaffinity(0))
    if len(allowed)<4: raise SystemExit('require two separate worker CPUs, one controller CPU, one observer CPU')
    cpus=allowed[:4]
    source='ce9613752e4dcde5eaca050302e612e53300a7e2'
    target=args.bin.resolve()
    plan=dict(source=source,candidate_elf_sha256=digest(target),harness_sha256=digest(Path(__file__)),
         sample_s=10,elapsed_minutes=args.minutes,main_offer_per_second=16000,ordinary_keys=32768,
         deadline_gate="all planned completed, full oracle, 99.9% before cutoff",cpu_hz=os.sysconf('SC_CLK_TCK'),
         pss_drift_gate="median minute 50-59 versus 10-19 <= max(5%,1024 KiB), based on 10-second samples",
         role_population=100000,original_affinity=allowed,used_cpus=cpus,uname=platform.uname()._asdict())
    (out/'plan.json').write_text(json.dumps(plan,indent=2)+'\n')
    # The common lock protects participating tasks on a shared guest. No benchmark forks further processes.
    import fcntl
    with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        os.sched_setaffinity(0,{cpus[3]})
        cmd=['taskset','-c',','.join(map(str,cpus[:3])),str(target),str(args.minutes),','.join(map(str,cpus[:3]))]
        start=time.monotonic();samples=[];origin=None; live=None
        with (out/'native.jsonl').open('x') as stdout,(out/'native.err').open('x') as stderr, (out/'process.jsonl').open('x') as file:
            observer0=time.process_time_ns()
            with subprocess.Popen(cmd,stdout=stdout,stderr=stderr) as proc:
                deadline=start
                while proc.poll() is None:
                    if time.monotonic()-start>args.minutes*60+240:
                        proc.kill(); raise TimeoutError('drain exceeded four minutes')
                    try:
                        current=Path(f'/proc/{proc.pid}/exe').resolve(strict=True)
                        if current==target:
                            if live is None:live=digest(current)
                            row=sample(proc.pid);origin=origin or row['mono_ns'];row['relative_s']=(row['mono_ns']-origin)/1e9
                            samples.append(row)
                            print(json.dumps(row),file=file,flush=True)
                    except (FileNotFoundError,ProcessLookupError):
                        pass
                    deadline+=10
                    try: proc.wait(max(0,deadline-time.monotonic()))
                    except subprocess.TimeoutExpired: pass
                status=proc.returncode
            observer_cpu_ns=time.process_time_ns()-observer0
        usage=resource.getrusage(resource.RUSAGE_CHILDREN)
    (out/'lifecycle.json').write_text(json.dumps(dict(command=cmd,exit=status,wall_s=time.monotonic()-start,
            child_user_s=usage.ru_utime,child_system_s=usage.ru_stime,maxrss_KiB=usage.ru_maxrss,
            supervisor_cpu_ns=observer_cpu_ns,live_elf_sha256=live),indent=2)+'\n')
    if status: return status
    events=[json.loads(line) for line in (out/'native.jsonl').read_text().splitlines()]
    phases={e['name']:e for e in events if e['kind']=='phase'}
    glob=next(e for e in events if e['kind']=='global')
    hist={h['role']:h for h in glob['hist']}
    windows=[e for e in events if e['kind']=='window']
    n=hist['all_api']['count']
    h_ok=all((h['p999_ns'] is not None)==(h['count']>=100000) for e in [glob,*windows] for h in e['hist'])
    counts_ok=all(h['count']==(n if h['role'].startswith('all') else 4*n//5 if h['role'].startswith('get') else n//5) for h in hist.values())
    positions_ok=[e['window'] for e in windows]==list(range(1,args.minutes+1))
    phase=phases['schedule_drained']
    # Steady windows follow the native ready marker and include every successful ten-second sample.
    epoch=phases['workers_ready']['unix_ns']
    def steady(lo,hi):
        span=[r['pss_KiB'] for r in samples if lo*60<=(r['unix_ns']-epoch)/1e9<(hi+1)*60]
        return dict(samples=len(span),median_KiB=statistics.median(span) if span else None)
    warm,late=steady(10,19),steady(50,59)
    pss=(warm['samples']>=59 and late['samples']>=59 and
         late['median_KiB']-warm['median_KiB']<=max(1024,.05*warm['median_KiB'])) if args.minutes==60 else None
    gap=max((b['mono_ns']-a['mono_ns'] for a,b in zip(samples,samples[1:])),default=0)/1e9
    oracle=phases['oracle_complete']['detail']
    result=dict(mode='native memory, two disjoint key owners; same shared store',source=source,
        complete=n==16000*60*args.minutes and counts_ok and h_ok and positions_ok,
        offered=n,completed=n,cutoff=n-glob['after_cutoff'],cutoff_pct=100*(n-glob['after_cutoff'])/n,
        elapsed_s=phase['detail']['elapsed_ns']/1e9,measured_cpu_us_per_ordinary=phase['detail']['measured_process_cpu_ns']/n/1000,
        lifecycle_cpu_us_per_ordinary=(usage.ru_utime+usage.ru_stime)*1e6/n,
        supervisor_cpu_us_per_ordinary=observer_cpu_ns/n/1000,
        gross_throughput_ops_per_second=n/(phase['detail']['elapsed_ns']/1e9),role_histograms=hist,
        ttl_rounds=glob['ttl_rounds'],ttl_deferred=glob['ttl_deferred'],sweeps=glob['sweeps'],sweep_examined=glob['sweep_examined'],
        sweep_removed=glob['sweep_removed'],full_oracle=oracle,post_drop=phases['after_normal_drop']['detail'],
        sampled_pss_warm=warm,sampled_pss_late=late,pss_drift=pss,max_sample_gap_s=gap,live_elf_matches=live==plan['candidate_elf_sha256'],
        stable_proc_identity=len({(r['pid'],r['start_ticks']) for r in samples})==1,
        memory_by_phase={k:[e['rss_KiB'],e['pss_KiB']] for k,e in phases.items()})
    result['operational_gates']=result['complete'] and result['elapsed_s']>=60*args.minutes and result['cutoff_pct']>=99.9 and (
        result['ttl_deferred']==0 and oracle=={'full_values':32768,'ttl_absent':64} and result['post_drop']['released_strong_owners']==32768 and
        result['stable_proc_identity'] and result['live_elf_matches'] and gap<=20 and (pss if args.minutes==60 else True))
    (out/'summary.json').write_text(json.dumps(result,indent=2)+'\n')
    return 0 if result['operational_gates'] else 1
if __name__=='__main__':
    sys.exit(main())
