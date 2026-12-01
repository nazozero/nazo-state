#!/usr/bin/env python3
"""Run paired production-entry controls; retain compact JSONL plus independently hashable original outputs."""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess

def sha(path):
    with open(path, 'rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def stamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()

def schedule():
    work = ['read', 'changing_write', 'mixed50']
    labels = ['base', 'candidate', 'kevy', 'redis', 'valkey']
    for rnd in range(5):
        pair = labels[:2] if rnd % 2 == 0 else labels[1::-1]
        for name in work[rnd % 3:] + work[:rnd % 3]:
            yield [(rnd, name, 'throughput', label) for label in pair]
        # Rotate each complete five-engine block. Within each round keep the
        # same order in both passes so throughput/timing rankings stay separate.
        order = labels[rnd:] + labels[:rnd]
        if rnd % 2: order.reverse()
        for test in ['throughput', 'latency']:
            yield [(rnd, 'tx2', test, label) for label in order]

def main():
    parser = argparse.ArgumentParser()
    for label in ['base','candidate','redis','valkey','out','raw']:
        parser.add_argument('--' + label, required=True, type=Path)
    parser.add_argument('--cpus', default='0,1,2,3')
    parser.add_argument('--lock', default='/tmp/nazo-state-round5-timing.lock')
    parser.add_argument('--paired-only', action='store_true', help='base vs candidate only; no official reference reruns')
    parser.add_argument('--only', action='append', metavar='ROUND/WORKLOAD/PASS',
                        help='repeat entire specified comparison block, in its original order')
    a = parser.parse_args()
    for arg in ['base','candidate','redis','valkey','out','raw']:
        setattr(a, arg, getattr(a, arg).resolve())
    a.out.mkdir(parents=True, exist_ok=False)
    a.raw.mkdir(parents=True, exist_ok=False)
    servers = {'redis': a.redis, 'valkey': a.valkey}
    groups = list(schedule())
    if a.paired_only:
        # Keep adjacent base/candidate, reversing which arm goes first in odd rounds.
        pairs = []
        for group in groups:
            rnd, work, test, _ = group[0]
            labels = ['base','candidate'] if rnd % 2 == 0 else ['candidate','base']
            pairs.append([(rnd,work,test,label) for label in labels])
        groups = pairs
    if a.only:
        selected = {block for block in a.only}
        def block_name(group):
            return '/'.join(str(v) for v in group[0][:3])
        if selected - {block_name(group) for group in groups}:
            parser.error('unknown comparison block')
        groups = [group for group in groups if block_name(group) in selected]
    manifest = {
        'utc_start': stamp(), 'platform': platform.platform(),
        'affinity_available': sorted(os.sched_getaffinity(0)), 'affinity_used': a.cpus,
        'hardware_exclusive': False,
        'cpu_model': next(l.split(':',1)[-1].strip() for l in Path('/proc/cpuinfo').read_text().splitlines() if l.startswith('model name')),
        'cgroup': Path('/proc/self/cgroup').read_text().strip(),
        'cpu_max': Path('/sys/fs/cgroup/cpu.max').read_text().strip() if Path('/sys/fs/cgroup/cpu.max').exists() else None,
        'binaries': {n: {'path':str(getattr(a,n)), 'sha256':sha(getattr(a,n))} for n in ['base','candidate','redis','valkey']},
        'server_versions': {n:subprocess.check_output([path,'--version'],text=True).strip() for n,path in servers.items()},
        'driver_for_references':'base', 'kevy':'7.0.0; exact registry checksum in acceptance/Cargo.lock',
        'tail_rule':'at least 100,000 samples in that process and population',
        'aggregate':'client and managed server CPU and simultaneous sampled RSS/PSS peaks',
        'plan': groups,
    }
    (a.out/'plan.json').write_text(json.dumps(manifest,indent=2)+'\n')
    with (a.out/'rows.jsonl').open('x') as rows, open(a.lock,'a') as lock:
        for group in groups:
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for rnd, work, pass_, label in group:
                    ident = f'{work}-{pass_}-r{rnd}-{label}'
                    engine = 'nazo' if label in ['base','candidate'] else label
                    driver = a.candidate if label == 'candidate' else a.base
                    cmd = ['taskset','-c',a.cpus,str(driver),'--engine',engine,
                           '--workload',work,'--mode','memory','--pass',pass_,
                           '--threads','4','--shards','256','--keys','65536','--payload','64',
                           '--seconds','5' if pass_ == 'latency' else '2','--warmup','0.25',
                           '--seed',str(42 + 17*rnd),'--pipeline','1','--io-threads','1',
                           '--directory',str(a.raw/'data')]
                    if engine in servers: cmd += ['--server',str(servers[engine])]
                    started = stamp()
                    out = a.raw/(ident+'.json')
                    err = a.raw/(ident+'.stderr')
                    with out.open('x') as o, err.open('x') as e:
                        subprocess.run(cmd,stdout=o,stderr=e,timeout=150,check=True)
                    result = json.loads(out.read_text())['result']
                    measured = result['measurement']
                    oracle = result['oracle']
                    if not oracle['passed'] or measured['errors'] or measured['operations'] <= 0:
                        raise RuntimeError(f'failed validation: {ident}')
                    if work == 'tx2' and (oracle['kind'] != 'exact_per_key_net_delta' or oracle['verified_keys'] != 65536):
                        raise RuntimeError(f'incomplete transaction oracle: {ident}')
                    lat = measured['latency']
                    if pass_ == 'latency':
                        if lat['samples'] != measured['operations'] or lat['samples'] < 100000 or lat['p999_ns'] is None:
                            raise RuntimeError(f'unqualified aggregate histogram: {ident}')
                    row = {
                        'round':rnd,'workload':work,'pass':pass_,'engine':label,
                        'started':started,'finished':stamp(),'sha256':sha(out),
                        'oracle':oracle,'errors':measured['errors'],'operations':measured['operations'],
                        'elapsed_s':measured['elapsed_seconds'],'ops_s':measured['operations_per_second'],
                        'cpu_ns_op':measured['total_cpu_ns_per_operation'], **measured['total_sampled_peak'],
                        'samples':lat['samples'],'p95_ns':lat['p95_ns'],'p99_ns':lat['p99_ns'],'p999_ns':lat['p999_ns'],
                    }
                    rows.write(json.dumps(row,separators=(',',':'))+'\n')
                    rows.flush()
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)

if __name__ == '__main__':
    main()
