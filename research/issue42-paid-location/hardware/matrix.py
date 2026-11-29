#!/usr/bin/env python3
"""C1 same-build controls, fixed source and ELF, serialized compact observations."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
CRATE = HERE / 'controls'
BINARY = CRATE / 'target/release/paid-location-controls'
OLD = REPO / 'research/round5-integrated'
WRAPPER = OLD / 'hardware/run_observed.py'

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def sources():
    paths = []
    for root in [CRATE, OLD/'prototype', OLD/'arena', REPO/'src']:
        paths.extend(p for p in root.rglob('*') if p.is_file() and 'target' not in p.parts
                     and p.suffix in {'.rs','.toml','.lock'})
    paths += [REPO/'Cargo.toml', REPO/'Cargo.lock', REPO/'benchmarks/src/resources.rs',
              WRAPPER, Path(__file__)]
    return {str(p.relative_to(REPO)):digest(p) for p in sorted(set(paths))}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--scratch', type=Path, required=True)
    p.add_argument('--cargo-home', type=Path, required=True)
    p.add_argument('--latency', action='store_true')
    p.add_argument('--cpus', default='0')
    p.add_argument('--ops', type=int, default=2_000_000)
    p.add_argument('--repetitions', type=int, default=3)
    a = p.parse_args()
    before = sources()
    dirty = subprocess.check_output(['git','status','--porcelain','--',*before],cwd=REPO,text=True)
    if dirty.strip(): raise SystemExit('measured source must be committed:\n'+dirty)
    if a.output.exists() and any(a.output.iterdir()): raise SystemExit('output must be new')
    a.output.mkdir(parents=True,exist_ok=True);a.scratch.mkdir(parents=True,exist_ok=True)
    env=dict(os.environ,CARGO_HOME=str(a.cargo_home))
    build=['/home/agent/.cargo/bin/cargo','+1.100.0','build','--release','--offline','--locked',
           '--manifest-path',str(CRATE/'Cargo.toml')]
    subprocess.run(build,cwd=REPO,env=env,check=True)
    if before != sources(): raise SystemExit('source changed during build')
    ordinary=['baseline','box-old','box-direct','arena-old','arena-direct']
    prepared=['baseline','box-old','box-narrow','arena-old','arena-narrow']
    cases=[]
    for rep in range(a.repetitions):
        group=[]
        for n in ([65536] if a.latency else [4096,65536]):
            group += [dict(rep=rep,kind=k,workload=w,keys=n) for k in ordinary for w in ['read','miss','ttl-read']]
            group += [dict(rep=rep,kind=k,workload=w,keys=n) for k in prepared
                      for w in (['hot','partial'] if a.latency else ['build','resolve','hot','partial'])]
        random.Random(4220261129+rep).shuffle(group)
        cases.extend(group)
    manifest={'head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),
              'sources':before,'binary_sha256':digest(BINARY),'runner_sha256':digest(Path(__file__)),
              'build_command':build,'argv':sys.argv,'order':cases,'latency_pass':a.latency,
              'measurement_operations':a.ops,'classification':'exploratory; #35 physical admission blocked'}
    (a.output/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    with (a.output/'runs.jsonl').open('w') as out:
        for order,c in enumerate(cases):
            receipt=a.scratch/f'run-{order:04}.json'
            cmd=[sys.executable,str(WRAPPER),'--cpus',a.cpus,'--output',str(receipt),'--repo',str(REPO),'--',
                 str(BINARY),c['kind'],c['workload'],str(c['keys']),str(a.ops),'1' if a.latency else '0','16']
            r=subprocess.run(cmd,cwd=REPO,text=True,capture_output=True)
            raw=json.loads(receipt.read_text()) if receipt.exists() else {'stderr':r.stderr,'exit_code':r.returncode}
            try: data=json.loads(raw.get('stdout',''))
            except json.JSONDecodeError: data=None
            row={'order':order,**c,'observation':data,
                 **{k:raw.get(k) for k in ['exit_code','timed_out','binary_sha256_before','binary_sha256_after',
                    'initial_observed_affinity','resource_samples','whole_process_user_cpu_seconds',
                    'whole_process_system_cpu_seconds','whole_process_wall_seconds','minor_faults',
                    'major_faults','voluntary_context_switches','involuntary_context_switches','wait4_maxrss_kib']}}
            if r.returncode:row['error']=raw.get('stderr')
            out.write(json.dumps(row,separators=(',',':'))+'\n');out.flush()
            if r.returncode or data is None or raw.get('binary_sha256_before')!=manifest['binary_sha256']:
                raise SystemExit('failed row retained')
            print(json.dumps({'order':order,**c,'ns':data['data']['result']['ns_per_operation']}),flush=True)
    final={'sources_unchanged':before==sources(),'binary_unchanged':digest(BINARY)==manifest['binary_sha256'],
           'rows':len(cases),'run_sha256':digest(a.output/'runs.jsonl')}
    (a.output/'verification.json').write_text(json.dumps(final,indent=2)+'\n')
    if not all(final[k] for k in ['sources_unchanged','binary_unchanged']): raise SystemExit('binding changed')

if __name__=='__main__': main()
