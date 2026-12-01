"""Fixed five-block, simultaneous-source control. Preserve phase data in compact CSV."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
from pathlib import Path

LOCK = '/tmp/nazo-state-round5-timing.lock'
FIELDS = ['run','round','value','callers','pair','slot','engine','ops','wall_ns','cpu_ns','checksums']
RUN_FIELDS = ['run','pid','route','layout','voluntary_ctxt','involuntary_ctxt','minor_fault','major_fault','cpu_pin']

def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def run_entry(run, entry, work, phases, runs, build):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    result = subprocess.run([str(work/entry['value']/'control'), *entry['argv']], capture_output=True, text=True)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    if result.returncode or result.stderr:
        raise RuntimeError(f'{entry}: {result.returncode}: {result.stderr[-1800:]}')
    rows = [json.loads(line) for line in result.stdout.splitlines()]
    meta, pin, complete = rows[0], rows[1], rows[-1]
    n = entry['callers']
    if (meta['type'], pin['type'], complete['type']) != ('metadata', 'worker_affinity', 'complete'):
        raise ValueError('invalid output structure')
    if (not complete['ok'] or (complete['measured_phases'],complete['warmup_phases']) != (8,8)
            or len(rows) != 11 or not meta['actual_layout_equal'] or not pin['applied']
            or pin['observed_cpu_after_setup'] != entry['cpus']
            or meta['source_manifest'] != {'baseline':build['baseline_store_sha256'],
              'candidate':build['candidate_store_sha256'], 'payload': entry['value']}):
        raise ValueError('incomplete evidence or builder mismatch')
    runs.writerow(dict(zip(RUN_FIELDS, [run, meta['pid'], meta['route_fingerprint_fnv64'],
        meta['bucket_fingerprint_fnv64'], after.ru_nvcsw-before.ru_nvcsw,
        after.ru_nivcsw-before.ru_nivcsw, after.ru_minflt-before.ru_minflt,
        after.ru_majflt-before.ru_majflt, '+'.join(map(str,entry['cpus']))])))
    ratios = []
    for pair, other in [('A_vs_B','B'), ('A_vs_C','C')]:
        group = [r for r in rows[2:-1] if r['pair'] == pair]
        order = ['A',other,other,'A'] if entry['round']%2 == 0 else [other,'A','A',other]
        if [r['slot'] for r in group] != [0,1,2,3] or [r['engine'] for r in group] != order:
            raise ValueError('phase order changed')
        for r in group:
            if (not r['measured'] or not r['oracle_ok'] or r['workload'] != 'tx2'
                    or r['full_state_keys_checked'] != 16384 or r['operations'] != n*entry['ops']
                    or r['block'] != entry['round'] or r['threads'] != n
                    or r['bucket_fingerprint_fnv64'] != meta['bucket_fingerprint_fnv64']
                    or r['worker_checksums'] != group[0]['worker_checksums']):
                raise ValueError('phase identity or oracle failed')
            phases.writerow(dict(zip(FIELDS, [run,entry['round'],entry['value'],n,pair,r['slot'],
                r['engine'],r['operations'],r['wall_ns'],r['process_cpu_ns'],
                '+'.join(map(str,r['worker_checksums']))])))
        def ratio(field):
            def gm(engine):
                return statistics.geometric_mean(r[field] for r in group if r['engine']==engine)
            return gm(other)/gm('A')
        ratios.append([entry['round'],entry['value'],n,pair,
                       ratio('throughput_ops_s'),ratio('cpu_ns_per_op')])
    return ratios

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--work',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--cpus',default='0,1,2,3')
    args = p.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    if any(args.out.iterdir()):
        raise ValueError('use a new result directory')
    build = json.loads((args.work/'build.json').read_text())
    cpus = list(map(int,args.cpus.split(',')))
    if len(cpus)!=4 or len(set(cpus))!=4 or not set(cpus)<=os.sched_getaffinity(0):
        raise ValueError('need four accessible logical CPUs')
    for name in ['inline64','i64']:
        if sha(args.work/name/'control') != build['controls'][name]['sha256']:
            raise ValueError('control binary changed')
    schedule=[]
    for round_ in range(5):
        order = [('i64',1),('inline64',4),('i64',4),('inline64',1)]
        for value,n in order[round_%4:]+order[:round_%4]:
            ops = 1048576//n
            argv = ['--threads',str(n),'--ops',str(ops),'--warmup','4096',
                    '--rounds','1','--round-start',str(round_),'--keys','16384',
                    '--shards','256','--seed',str(424200+round_),'--workloads','tx2',
                    '--pin-workers',','.join(map(str,cpus[:n]))]
            schedule.append(dict(round=round_,value=value,callers=n,cpus=cpus[:n],ops=ops,argv=argv))
    plan=dict(cases=schedule,platform=platform.platform(),allowed_cpus=sorted(os.sched_getaffinity(0)),
              no_retry=True,timing_lock=LOCK,runner_sha256=sha(Path(__file__)))
    (args.out/'plan.json').write_text(json.dumps(plan,indent=1)+'\n')
    shutil.copyfile(args.work/'build.json',args.out/'build.json')
    with open(LOCK,'a') as timing_lock, (args.out/'phases.csv').open('x') as phasefile, (args.out/'processes.csv').open('x') as procfile, (args.out/'ratios.csv').open('x') as ratiofile:
        print('Waiting for timing lock', flush=True)
        fcntl.flock(timing_lock, fcntl.LOCK_EX)
        print('Timing lock acquired', flush=True)
        phases=csv.DictWriter(phasefile,fieldnames=FIELDS); phases.writeheader()
        runs=csv.DictWriter(procfile,fieldnames=RUN_FIELDS); runs.writeheader()
        ratios=csv.writer(ratiofile); ratios.writerow(['round','value','callers','pair','throughput_ratio','cpu_op_ratio'])
        for i,entry in enumerate(schedule):
            ratios.writerows(run_entry(i,entry,args.work,phases,runs,build))
            phasefile.flush(); procfile.flush(); ratiofile.flush()
        print('Completed all 20 PIDs',flush=True)

if __name__ == '__main__':
    main()
