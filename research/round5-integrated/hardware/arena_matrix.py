#!/usr/bin/env python3
"""Source-bound C5 arena/boxed scalar/TTL discriminators; all runs retained compactly."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys

HERE=Path(__file__).resolve().parent
REPO=HERE.parents[2]
PROTO=HERE.parent/'arena'
BOXED=HERE.parent/'prototype'
BINARY=PROTO/'target/release/examples/arena_bench'
def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def sources():
    paths=[p for base in [PROTO,BOXED,REPO/'src'] for p in base.rglob('*') if p.is_file() and 'target' not in p.parts and p.suffix in {'.rs','.toml','.lock'}]
    paths += [REPO/'Cargo.toml',REPO/'Cargo.lock',HERE/'run_observed.py',HERE/'arena_matrix.py']
    return {str(p.relative_to(REPO)):digest(p) for p in sorted(set(paths))}
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output',type=Path,required=True);p.add_argument('--scratch',type=Path,required=True)
    p.add_argument('--kinds',default='baseline,boxed-inline,boxed-side,arena-inline,arena-side')
    p.add_argument('--workloads',default='read,miss,prepared,renew-extend,tx2,churn,sparse-expire,stale-expire')
    p.add_argument('--sizes',default='4096');p.add_argument('--ops',type=int,default=300000)
    p.add_argument('--sweep-ops',type=int,default=10000);p.add_argument('--repetitions',type=int,default=3)
    p.add_argument('--latency',action='store_true');p.add_argument('--shards',type=int,default=16)
    p.add_argument('--cpus',default='0');p.add_argument('--cargo-home',type=Path,required=True)
    a=p.parse_args();before=sources()
    dirty=subprocess.check_output(['git','status','--porcelain','--',*before],cwd=REPO,text=True)
    if dirty.strip():raise SystemExit('measured source must be committed:\n'+dirty)
    if a.output.exists() and any(a.output.iterdir()):raise SystemExit('output must be empty')
    a.output.mkdir(parents=True,exist_ok=True);a.scratch.mkdir(parents=True,exist_ok=True)
    env=dict(os.environ,CARGO_HOME=str(a.cargo_home))
    build=['/home/agent/.cargo/bin/cargo','+1.100.0','build','--release','--offline','--manifest-path',str(PROTO/'Cargo.toml'),'--example','arena_bench']
    subprocess.run(build,cwd=REPO,env=env,check=True)
    if before!=sources():raise SystemExit('source changed during build')
    cases=[]
    for rep in range(a.repetitions):
        group=[dict(rep=rep,kind=k,workload=w,keys=int(n)) for k in a.kinds.split(',') for w in a.workloads.split(',') for n in a.sizes.split(',')]
        random.Random(3720261129+rep).shuffle(group);cases+=group
    manifest={'head':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),'sources':before,'binary_sha256':digest(BINARY),'runner_sha256':digest(Path(__file__)),'build_command':build,'argv':sys.argv,'order':cases,'classification':'exploratory; #35 physical admission blocked'}
    (a.output/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    with(a.output/'runs.jsonl').open('w')as out:
        for order,c in enumerate(cases):
            ops=a.sweep_ops if c['workload'] in {'sparse-expire','stale-expire'} else a.ops
            receipt=a.scratch/f'run-{order:04}.json'
            cmd=[sys.executable,str(HERE/'run_observed.py'),'--cpus',a.cpus,'--output',str(receipt),'--repo',str(REPO),'--',str(BINARY),c['kind'],c['workload'],str(c['keys']),str(ops),'1'if a.latency else'0',str(a.shards)]
            r=subprocess.run(cmd,cwd=REPO,text=True,capture_output=True)
            raw=json.loads(receipt.read_text())if receipt.exists()else{'stderr':r.stderr,'exit_code':r.returncode}
            try:data=json.loads(raw.get('stdout',''))
            except json.JSONDecodeError:data=None
            row={'order':order,**c,'data':data,**{k:raw.get(k)for k in ['exit_code','timed_out','binary_sha256_before','binary_sha256_after','initial_observed_affinity','resource_samples','process_tree_rss_peak_observed_kib','process_tree_pss_peak_observed_kib','whole_process_user_cpu_seconds','whole_process_system_cpu_seconds','whole_process_wall_seconds','minor_faults','major_faults','voluntary_context_switches','involuntary_context_switches']}}
            if r.returncode:row['error']=raw.get('stderr')
            out.write(json.dumps(row,separators=(',',':'))+'\n');out.flush()
            if r.returncode or not data or raw.get('binary_sha256_before')!=manifest['binary_sha256']:raise SystemExit('failed row retained')
            print(json.dumps({'order':order,**c,'ns':data['result']['ns_per_operation']}),flush=True)
    after=sources();final={'sources_unchanged':before==after,'binary_unchanged':digest(BINARY)==manifest['binary_sha256'],'rows':len(cases),'run_sha256':digest(a.output/'runs.jsonl')}
    (a.output/'verification.json').write_text(json.dumps(final,indent=2)+'\n')
    if not all(final[k]for k in ['sources_unchanged','binary_unchanged']):raise SystemExit('binding changed')
if __name__=='__main__':main()
