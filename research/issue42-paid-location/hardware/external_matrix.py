#!/usr/bin/env python3
"""#42 source/actual-ELF bound byte-path matrix; every aggregate run is retained.

This is a new key-specific trace, not a replay of C5. It never self-certifies
physical isolation, PMU availability or an open-loop service-latency result.
"""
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
PARENT = REPO / 'research/round5-integrated'
EXTERNAL = HERE / 'external'
BINARY = EXTERNAL / 'target/release/issue42-reference-bench'
OBSERVED = PARENT / 'hardware/run_observed.py'


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def sources():
    roots = [REPO/'src', REPO/'benchmarks/src', PARENT/'prototype', PARENT/'arena',
             HERE.parent/'direct-native', HERE.parent/'grouped-swiss', EXTERNAL]
    paths = [REPO/'Cargo.toml', REPO/'Cargo.lock', Path(__file__), OBSERVED,
             HERE/'C2_EXTERNAL_PLAN.md']
    for root in roots:
        paths.extend(p for p in root.rglob('*') if p.is_file() and 'target' not in p.parts
                     and p.suffix in {'.rs', '.toml', '.lock'})
    return {str(p.relative_to(REPO)): digest(p) for p in sorted(set(paths))}


def validate_report(report, case, a):
    measured = report.get('measurement', {})
    valid = report.get('validation', {})
    config = report.get('config', {})
    expected = a.ops * case['threads']
    return (
        report.get('candidate_variant') == case['engine']
        and config.get('threads') == case['threads']
        and config.get('workload') == case['workload']
        and config.get('seed') == a.seed + case['repetition']
        and config.get('shards') == a.shards and config.get('mode') == 'memory'
        and config.get('engine') == ('kevy' if case['engine'] == 'kevy' else 'nazo')
        and config.get('keys') == a.keys and config.get('payload') == a.payload
        and config.get('hot') == (case['distribution'] == 'hot')
        and config.get('hot_keys') == a.hot_keys
        and report.get('ops_per_worker') == a.ops
        and report.get('warmup_ops_per_worker') == a.warmup_ops
        and measured.get('attempted_operations') == expected
        and measured.get('successful_operations') == expected
        and measured.get('errors') == 0
        and valid.get('warmup_shadow_matches') is True
        and valid.get('measured_shadow_matches') is True
        and valid.get('final_state', {}).get('all_bytes_equal') is True
        and valid.get('final_state', {}).get('keys_checked') == a.keys
        and valid.get('final_state', {}).get('resident_len') == a.keys
        and len(measured.get('workers', [])) == case['threads']
        and (not a.latency or (measured.get('latency') or {}).get('samples') == expected)
        and (a.latency or measured.get('latency') is None)
        and all(w.get('attempted') == a.ops and w.get('errors') == 0
                and (not a.latency or (w.get('latency') or {}).get('samples') == a.ops)
                for w in measured.get('workers', []))
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--scratch', type=Path, required=True)
    p.add_argument('--cpus', default='0,1,2,3')
    p.add_argument('--threads', default='1,4')
    p.add_argument('--workloads', default='read,mixed50,write,ttl_read')
    p.add_argument('--engines', default='baseline,box-direct,arena-direct,direct-native,grouped-swiss,kevy')
    p.add_argument('--distributions', default='uniform,hot')
    p.add_argument('--hot-keys', type=int, default=64)
    p.add_argument('--ops', type=int, default=3_000_000)
    p.add_argument('--warmup-ops', type=int, default=20_000)
    p.add_argument('--repetitions', type=int, default=3)
    p.add_argument('--latency', action='store_true')
    p.add_argument('--keys', type=int, default=65536)
    p.add_argument('--shards', type=int, default=16)
    p.add_argument('--payload', type=int, default=64)
    p.add_argument('--seed', type=int, default=20261129)
    p.add_argument('--cargo-home', type=Path, required=True)
    a = p.parse_args()
    cpus = list(map(int, a.cpus.split(',')))
    workers = list(map(int, a.threads.split(',')))
    engines = a.engines.split(',')
    workloads = a.workloads.split(',')
    distributions = a.distributions.split(',')
    if not set(engines) <= {'baseline','box-direct','arena-direct','direct-native','grouped-swiss','kevy'}:
        raise SystemExit('unknown engine')
    if not set(workloads) <= {'read','mixed50','write','ttl_read'} or not set(distributions) <= {'uniform','hot'}:
        raise SystemExit('unknown workload or distribution')
    if len(cpus) != len(set(cpus)) or min(workers)<1 or max(workers)>len(cpus):
        raise SystemExit('supply distinct logical CPUs and at least N CPUs for every N-worker case')
    if not 0 < a.ops <= 3_000_000 or a.warmup_ops<0 or a.repetitions != 3:
        raise SystemExit('require 1..3000000 operations, nonnegative warmup and exactly three repeats')
    if a.latency and a.ops < 100_000:
        raise SystemExit('latency matrix requires at least 100000 observations per worker')
    if a.keys<2 or a.payload<11 or a.hot_keys<1 or a.shards<1 or a.shards>65536 or a.shards&(a.shards-1):
        raise SystemExit('invalid key/payload/hot/shard configuration')
    before = sources()
    dirty = subprocess.check_output(['git','status','--porcelain','--',*before],cwd=REPO,text=True)
    if dirty.strip():
        raise SystemExit('commit the measured source before running this matrix:\n'+dirty)
    if a.output.exists() and any(a.output.iterdir()):
        raise SystemExit('output must be empty; all prior observations are retained')
    a.output.mkdir(parents=True,exist_ok=True)
    a.scratch.mkdir(parents=True,exist_ok=True)
    env = dict(os.environ, CARGO_HOME=str(a.cargo_home))
    env['PATH'] = '/home/agent/.cargo/bin:' + env.get('PATH','')
    build = ['/home/agent/.cargo/bin/cargo','+1.100.0','build','--release','--offline','--locked',
             '--manifest-path',str(EXTERNAL/'Cargo.toml')]
    subprocess.run(build,cwd=REPO,env=env,check=True)
    if sources()!=before:
        raise SystemExit('source changed during build')
    compiler = subprocess.check_output(['/home/agent/.cargo/bin/rustc','+1.100.0','-Vv'],text=True)
    if 'release: 1.100.0\n' not in compiler:
        raise SystemExit('compiler mismatch')
    binary = digest(BINARY)
    cases = []
    for rep in range(a.repetitions):
        group = [dict(repetition=rep,engine=e,threads=t,workload=w,distribution=d,
                      ops_per_worker=a.ops,logical_cpu_mask=cpus[:t])
                 for e in engines for t in workers for w in workloads for d in distributions]
        random.Random(a.seed+rep).shuffle(group)
        cases.extend(group)
    manifest = dict(schema_version=2,classification='exploratory shared guest; #35 admission blocked',
                    git_head=subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),
                    sources=before,binary_sha256=binary,rustc=compiler,build_command=build,
                    argv=sys.argv,run_order=cases,
                    input_trace='unique-key target bytes2..10; initial byte1 XOR128; shadow replay and complete final bytes',
                    logical_cpu_budget='first N logical CPUs per N-worker case; no exclusive physical reservation',
                    pmu_receipt_sha256=digest(PARENT/'hardware/admission.json'),
                    compact_rows_preserve_all_runs=True)
    (a.output/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    groups = {}
    with (a.output/'runs.jsonl').open('w') as out:
        for order,case in enumerate(cases):
            receipt = a.scratch/f'receipt-{order:04d}.json'
            env['ISSUE42_VARIANT'] = case['engine']
            env['ISSUE42_OPS'] = str(a.ops)
            env['ISSUE42_WARMUP_OPS'] = str(a.warmup_ops)
            env['ISSUE42_LATENCY'] = '1' if a.latency else '0'
            command = [sys.executable,str(OBSERVED),'--cpus',','.join(map(str,case['logical_cpu_mask'])),
                       '--repo',str(REPO),'--output',str(receipt),'--',str(BINARY),
                       '--engine','kevy' if case['engine']=='kevy' else 'nazo',
                       '--workload',case['workload'],'--mode','memory',
                       '--threads',str(case['threads']),'--keys',str(a.keys),'--shards',str(a.shards),
                       '--payload',str(a.payload),'--seed',str(a.seed+case['repetition']),
                       '--distribution',case['distribution'],'--hot-keys',str(a.hot_keys),
                       '--sample-every','1','--repetitions','1','--maintenance-ms','0','--pipeline','1']
            executed = subprocess.run(command,cwd=REPO,env=env,capture_output=True,text=True)
            raw = json.loads(receipt.read_text()) if receipt.exists() else {'stderr':executed.stderr}
            try: report = json.loads(raw.get('stdout',''))
            except json.JSONDecodeError: report = {'invalid_stdout':raw.get('stdout'),'stderr':raw.get('stderr')}
            bound = raw.get('binary_sha256_before') == binary == raw.get('binary_sha256_after')
            semantics = validate_report(report,case,a)
            key = (case['repetition'],case['threads'],case['workload'],case['distribution'])
            validation = report.get('validation',{})
            shadow_key = (validation.get('shadow_measured'),validation.get('shadow_warmup'),
                          {k:v for k,v in validation.get('final_state',{}).items() if k!='validation_ns'})
            equal = key not in groups or groups[key] == shadow_key
            groups.setdefault(key,shadow_key)
            keep = ['whole_process_wall_seconds','whole_process_user_cpu_seconds',
                    'whole_process_system_cpu_seconds','process_tree_rss_peak_observed_kib',
                    'process_tree_pss_peak_observed_kib','wait4_maxrss_kib','minor_faults','major_faults',
                    'voluntary_context_switches','involuntary_context_switches','exit_code','timed_out',
                    'initial_observed_affinity','resource_samples']
            row = dict(order=order,**case,report=report,
                       resources={k:raw.get(k) for k in keep},binary_binding_ok=bound,
                       semantic_validation_ok=semantics,matched_shadow_and_final_state=equal,
                       resource_scope='phase process endpoints are reported separately from whole-process setup/validation/destruction')
            out.write(json.dumps(row,separators=(',',':'))+'\n');out.flush()
            if executed.returncode or not bound or not semantics or not equal:
                raise SystemExit('failed observation retained; matrix stopped')
            print(json.dumps(dict(completed=order+1,total=len(cases),**case)),flush=True)
    unchanged = before==sources() and binary==digest(BINARY)
    (a.output/'completion.json').write_text(json.dumps(dict(all_bindings_unchanged=unchanged,
        completed_runs=len(cases),matched_trace_groups=len(groups),hardware_admission='blocked',
        runs_sha256=digest(a.output/'runs.jsonl')),indent=2)+'\n')
    if not unchanged:
        raise SystemExit('source or actual binary changed; observations retained but not accepted')


if __name__=='__main__':
    main()
