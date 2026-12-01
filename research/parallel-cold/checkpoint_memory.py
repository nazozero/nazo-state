#!/usr/bin/env python3
"""Twelve pre-registered checkpoint-memory observations from existing images."""
import argparse
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import time
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
LOCK = Path('/tmp/nazo-state-round5-timing.lock')
loader = importlib.util.spec_from_file_location('cold_checkpoint_helper', HERE/'run.py')
helper = importlib.util.module_from_spec(loader)
loader.loader.exec_module(helper)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def load(path):
    return json.loads(path.read_text())


def save(path, value):
    path.write_text(json.dumps(value,indent=2,ensure_ascii=False,allow_nan=False)+'\n')


def make_plan(args):
    require(not os.environ.get('LD_PRELOAD'), 'unexpected LD_PRELOAD')
    source = args.source_results.resolve()
    cold = load(source/'plan.json')
    audit = load(source/'AUDIT_COLD.json')
    memory_audit = load(source.parent/'ordinary-memory/independent-audit.json')
    require(audit['data_valid'] and audit['measured_processes']==144 and memory_audit['data_valid'],
            'existing cold and ordinary-memory audits must finish first')
    require(cold['keys']==1024 and cold['callers']==4 and cold['shards']==256, 'unexpected original configuration')
    variants = {engine:label for label,_,engine in cold['variants']}
    require(set(variants)=={'serial','parallel'} and len(cold['variants'])==2, 'two original variants required')
    builds, prepared, fingerprints = {}, {}, {}
    for engine,label in variants.items():
        receipt_path = source/f'{label}-build.json'
        receipt = helper.validate_build(receipt_path,engine)
        builds[label] = dict(engine=engine,receipt=str(receipt_path),binary=receipt['binary'],
                             binary_sha256=receipt['binary_sha256'])
        fingerprints[str(receipt_path)] = helper.sha(receipt_path)
        for payload in (64,4096):
            path = source/f'p{payload}-n4096-snapshot'/f'{label}-prepared.json'
            rec = load(path)
            event = rec['event']; c = event['configuration']
            require(c['engine']==engine and c['payload']==payload and c['acknowledged']==4096 and
                    c['keys']==1024 and c['callers']==4 and c['shards']==256 and c['image']=='snapshot',
                    'prepared input configuration mismatch')
            require(event['successful_acks']==4096 and event['unacknowledged_operations']==0, 'prepared ACK count')
            prepared[f'{label}:{payload}'] = dict(receipt=str(path),configuration=c,files=rec['files'],
                                                 oracle_fnv1a64=event['oracle_fnv1a64'])
            fingerprints[str(path)] = helper.sha(path)
    for payload in (64,4096):
        require(len({prepared[f'{label}:{payload}']['oracle_fnv1a64'] for label in builds})==1,
                'prepared variants disagree')
    blocks = [(rep,payload) for rep in range(3) for payload in (64,4096)]
    random.Random(490171).shuffle(blocks)
    specs=[]
    for block,(rep,payload) in enumerate(blocks):
        order=['serial','parallel'] if rep%2==0 else ['parallel','serial']
        for engine in order:
            label=variants[engine]
            specs.append(dict(id=f'{len(specs):02d}-r{rep}-{label}-p{payload}',block=block,
                              rep=rep,payload=payload,variant=label,engine=engine,
                              phase='checkpoint',memory_observation=True))
    for path in (source/'plan.json',source/'AUDIT_COLD.json',source.parent/'ordinary-memory/independent-audit.json',
                 source/'environment.json',HERE/'run.py',Path(__file__),HERE/'CHECKPOINT_MEMORY_PLAN.md'):
        fingerprints[str(path)] = helper.sha(path)
    environment=load(source/'environment.json')
    affinity=environment['requested_child_affinity']
    require(affinity is None or (len(affinity)==len(set(affinity)) and
            set(affinity)<=os.sched_getaffinity(0)), 'original child affinity is unavailable')
    return dict(schema='bounded-checkpoint-memory-plan-v1',purpose='measure the confirmed full snapshot control-copy cost',
                source_results=str(source),output=str(args.out.resolve()),specs=specs,builds=builds,
                prepared=prepared,input_fingerprints=fingerprints,order_seed=490171,
                cache_policy='warm',sample_ms=1.0,timeout_seconds=120,
                child_affinity=environment['requested_child_affinity'],process_count=12,
                no_rust_or_production_changes=True,no_new_payload_key_or_history_dimensions=True)


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--source-results',type=Path,required=True)
    ap.add_argument('--out',type=Path,required=True)
    ap.add_argument('--plan',type=Path,default=HERE/'checkpoint-memory-plan.json')
    ap.add_argument('--execute',action='store_true')
    args=ap.parse_args()
    # Even planning validates ELF identities; serialize that work with studies.
    with LOCK.open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        plan=make_plan(args)
        if args.plan.exists():
            require(load(args.plan)==plan,'pre-registered plan changed')
        else:
            require(not args.execute,'save the independent plan before execution')
            save(args.plan,plan)
        print(json.dumps(dict(plan=str(args.plan),processes=12,execute=args.execute)),flush=True)
        if not args.execute:
            return
        out=args.out.resolve()
        require(not out.exists(),'output must be new; no retries or overwrite')
        out.mkdir(parents=True)
        save(out/'plan.json',plan)
        with (out/'execution-start.json').open('x') as marker:
            json.dump(dict(start_utc_ns=time.time_ns(),plan_sha256=helper.sha(args.plan)),marker)
        rows=[]
        for block in range(6):
            try:
                for spec in (s for s in plan['specs'] if s['block']==block):
                    prepared=plan['prepared'][f'{spec["variant"]}:{spec["payload"]}']
                    config=prepared['configuration']
                    source=Path(config['directory'])
                    require(helper.inventory(source)==prepared['files'],'prepared image inventory changed')
                    data=out/(spec['id']+'-data')
                    shutil.copytree(source,data)
                    call_args=SimpleNamespace(keys=1024,callers=4,shards=256,seed=config['seed'],
                        cache='warm',sample_ms=1.0,timeout=120,
                        cpu_set=set(plan['child_affinity']) if plan['child_affinity'] else None)
                    case=dict(payload=spec['payload'],acknowledged=4096,image='snapshot')
                    build=plan['builds'][spec['variant']]
                    require(helper.sha(Path(build['binary']))==build['binary_sha256'],'cold ELF changed')
                    command=helper.command(build['binary'],spec['engine'],'checkpoint',data,case,call_args)
                    receipt=helper.measured(command,data,out/spec['id'],True,call_args)
                    require(receipt['ready']['phase']==receipt['done']['phase']=='checkpoint','wrong observed phase')
                    require(receipt['verified']['successful_acks']==4096 and receipt['verified']['live_keys']==1024
                            and receipt['verified']['oracle_fnv1a64']==prepared['oracle_fnv1a64'],'full-value/ACK oracle')
                    m=receipt['memory']
                    names=dict(rss_resident_after_phase_kib=m['rss_resident_after_open_kib'],
                        pss_resident_after_phase_kib=m['pss_resident_after_open_kib'],
                        rss_before_phase_kib=m['rss_before_kib'],pss_before_phase_kib=m['pss_before_kib'],
                        rss_hwm_before_kib=m['rss_kernel_hwm_before_kib'],rss_hwm_after_kib=m['rss_kernel_hwm_after_kib'],
                        rss_hwm_increment_kib=m['rss_kernel_hwm_after_kib']-m['rss_kernel_hwm_before_kib'],
                        rss_sampled_peak_kib=m['rss_peak_sampled_kib'],pss_sampled_peak_kib=m['pss_peak_sampled_kib'],
                        pss_sampled_peak_minus_before_kib=m['pss_peak_sampled_kib']-m['pss_before_kib'],
                        sample_count=m['sample_count'],maximum_sample_gap_ns=m['maximum_sample_gap_ns'],
                        rss_hwm_includes_startup_and_prerequisite_open=True,pss_peak_is_sampled_lower_bound=True,
                        legacy_after_open_field_means='after checkpoint, not after open')
                    row=dict(**spec,memory=names,receipt=str(out/spec['id']/'receipt.json'),
                             wall_ns_diagnostic_only=receipt['done']['wall_ns'],oracle=receipt['verified'])
                    rows.append(row)
                    save(out/'observations.json',rows)
                    print(json.dumps(row),flush=True)
            finally:
                # The bounded twelve-process window stays exclusive. Closing
                # this context releases the lock on success or any exception.
                pass
        for path,expected in plan['input_fingerprints'].items():
            require(helper.sha(Path(path))==expected,'frozen input changed')
        paired=[]
        for payload in (64,4096):
            selected={(r['rep'],r['engine']):r['memory'] for r in rows if r['payload']==payload}
            fields={}
            for field in ('rss_hwm_before_kib','rss_hwm_after_kib','rss_hwm_increment_kib',
                          'pss_before_phase_kib','pss_sampled_peak_kib','pss_sampled_peak_minus_before_kib',
                          'pss_resident_after_phase_kib'):
                a=[selected[rep,'serial'][field] for rep in range(3)]
                b=[selected[rep,'parallel'][field] for rep in range(3)]
                diffs=[y-x for x,y in zip(a,b)]
                fields[field]=dict(serial_per_rep=a,parallel_per_rep=b,parallel_minus_serial_kib=diffs,
                                   median_difference_kib=statistics.median(diffs),
                                   ratio_per_rep=[y/x if x else None for x,y in zip(a,b)])
            paired.append(dict(payload=payload,repetitions=[0,1,2],metrics=fields))
        save(out/'summary.json',dict(processes=len(rows),data_valid=len(rows)==12,paired=paired,
            memory_pass_timing_is_not_primary_timing=True,
            scope='confirmed snapshot-copy memory question only; no hot-path win or source-level allocation elimination inferred'))
        print(json.dumps(dict(complete=True,processes=len(rows))),flush=True)


if __name__=='__main__':
    main()
