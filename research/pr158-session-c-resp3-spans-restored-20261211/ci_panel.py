#!/usr/bin/env python3
"""Explicit paired schedule over C's separately hashed CI runner copy."""
import argparse
import json
import math
import os
from pathlib import Path
import signal
import statistics
import sys
from types import SimpleNamespace

sys.dont_write_bytecode=True
HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE/'runtime'))
sys.path.insert(0,str(HERE/'vendor'))
import run as runner
import request_shapes
import session_b
import e_ci_study as inherited
from plans import AA_BOUNDS,METRICS,schedule,require_execution_ready

require,save,receipt,host=inherited.require,inherited.save,inherited.receipt,inherited.host


def summarize(rows,config,aa_summary=None):
    names=list(config['roles'])
    result=dict(ratio=names[1]+'/'+names[0],statistic='median of paired ratios',aa_bias_adjustment=None,
        cases=[],passed=True,automatic_performance_acceptance=False)
    aa_cases={row['label']:row for row in aa_summary['cases']} if aa_summary else {}
    for case in config['cases']:
        pairs=[]
        for pair in range(len(config['first_roles'])):
            observed=[row for row in rows if row['case']['label']==case['label'] and row['pair']==pair]
            require(len(observed)==2 and {row['role'] for row in observed}==set(names),'incomplete pair')
            values={row['role']:row for row in observed}
            ratios={}
            for metric in METRICS:
                numbers=[values[name][metric] for name in names]
                require(all(isinstance(v,(int,float)) and math.isfinite(v) and v>0 for v in numbers),
                        'nonpositive/nonfinite metric cannot be imputed: '+metric)
                ratios[metric]=numbers[1]/numbers[0]
            pairs.append(dict(pair=pair,order=[row['role'] for row in observed],ratios=ratios,
                quality_passed=all(row['reporting_gates_passed'] for row in observed)))
        medians={metric:statistics.median(pair['ratios'][metric] for pair in pairs) for metric in METRICS}
        quality=all(pair['quality_passed'] for pair in pairs)
        gates={metric:dict(median_ratio=medians[metric],inclusive_bounds=bounds,
            passed=bounds[0]<=medians[metric]<=bounds[1]) for metric,bounds in AA_BOUNDS.items()} if config['kind']=='aa' else {}
        aa_valid=quality and all(gate['passed'] for gate in gates.values()) if config['kind']=='aa' else aa_cases.get(case['label'],{}).get('passed',False)
        passed=quality and aa_valid
        consistency={metric:dict(improved_pairs=sum(pair['ratios'][metric]>1 if metric=='commands_per_second'
                    else pair['ratios'][metric]<1 for pair in pairs),pairs=len(pairs)) for metric in METRICS}
        result['cases'].append(dict(label=case['label'],case=case,pairs=pairs,median_ratios=medians,gates=gates,
            reporting_gates_passed=quality,aa_valid=aa_valid,passed=passed,repeat_direction=consistency,
            classification='eligible_for_review_not_automatic_acceptance' if passed else 'diagnostic_invalid_for_positive_claims'))
        result['passed'] &= passed
    result['contract']='Every pair retained. AA outside bounds or sample/time failure marks this case diagnostic; AB still runs. No trimming, threshold changes, AA subtraction or cross-job pooling.'
    return result


def main():
    require_execution_ready()
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--config',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--aa-summary',type=Path)
    a=p.parse_args()
    config=json.loads(a.config.read_text())
    output=a.output.resolve();output.mkdir(parents=True,exist_ok=False)
    (output/'samples').mkdir()
    resource=config['resources']
    require(set(resource['server_cpus']).isdisjoint(resource['client_cpus']),'CPU masks overlap')
    require(set(resource['server_cpus']+resource['client_cpus'])<=os.sched_getaffinity(0),'CPU masks unavailable')
    manifests,contracts,verifications={},{},{}
    for role,item in config['roles'].items():
        require(runner.digest(item['path'])==item['sha256'],'server manifest changed')
        manifest=json.loads(Path(item['path']).read_text())
        contracts[role],verifications[role]=session_b.validate_manifest(manifest)
        manifests[role]=manifest
    require(len({json.dumps(v,sort_keys=True) for v in contracts.values()})==1,'unmatched server contracts')
    builder=session_b.builder_identity(HERE/'runtime/session-b-build-reviewed-v1.py')
    attachment=runner.wire_attachment(Path(config['wire_manifest']),contracts)
    wire=attachment['manifest']['binary']['path']
    expected=schedule(config['cases'],list(manifests),config['first_roles'])
    identity=dict(config=config,config_file=receipt(a.config),schedule=expected,host_before=host(),
        manifests=manifests,server_contracts=contracts,server_verification=verifications,
        wire_driver_attachment=attachment,reviewed_builder=builder,
        harness={str(path.relative_to(HERE)):receipt(path) for path in sorted(HERE.rglob('*')) if path.is_file()},
        cpu_scope='server process; separately sampled complete driver processes and their sum retained',
        client_sampling='All ready + peer check, thread-before, client-before, server-before, original wall interval, server-after, client-after, thread-after, then finish. Thread observations and extra proc reads remain outside the original server CPU/wall interval. Short serial sampling skew is retained, not subtracted.',
        thread_observation='Persist actual TIDs, comm and affinity at both outside boundaries; named I/O reactors must match the explicit topology and remain stable. Write stays single reactor under both CPU layouts.',
        native_shards=dict(status='not_measured',reason='TCP-only study; no substituted Native driver'))
    save(output/'identity.json',identity)
    rows=[]
    with (output/'runs.jsonl').open('w') as stream:
        for item in expected:
            case=item['case'];functional=config['kind']=='smoke'
            runtime_args=SimpleNamespace(storage=Path(config['storage']),keys=case['keys'],tcp4_keys=case['keys'],
                resident_keys=None,value_bytes=case['value_bytes'],tcp4_value_bytes=case['value_bytes'],
                key_bytes=8,pipeline=case['pipeline'],resp_version=case['resp_version'],mget_keys=case['mget_keys'],
                tracking_state=case['tracking_state'],shared_reads=False,server_manifest_format='session-b',
                effective_server_maxclients=resource['server_maxclients'],server_cpus=resource['server_cpus'],
                client_cpus=resource['client_cpus'],max_driver_mib=256,max_wal_mib=case['wal_mib'],
                request_shape=case['request_shape'],
                observed_topology=resource['topology'],
                min_batches=1 if functional else 1000,max_batches=1 if functional else 10000000,
                ms=1 if functional else config['milliseconds'],max_ms=config['loop_time_budget_ms'],timeout=120,
                workloads=[case['workload']],surfaces=[case['surface']])
            runtime_args.request_memory_plans=request_shapes.plans(runtime_args,runner.mget_memory_bound)
            runtime_args.storage.mkdir(parents=True,exist_ok=True)
            runtime_args.mget_driver_memory_plans=runner.mget_memory_plans(runtime_args)
            directory=output/'samples'/f"{item['ordinal']:04d}-{item['role']}-{case['label']}"
            directory.mkdir()
            before=host()
            row=runner.run_cell(runtime_args,manifests[item['role']],wire,
                (case['surface'],case['mode'],case['workload']),item['role'],item['pair'],directory)
            quality=(row['minimum_batches_met'] and row['time_target_met'] and
                     all(sample['batches']>=1000 and sample['seconds']>=config['milliseconds']/1000 for sample in row['samples']))
            row.update(ordinal=item['ordinal'],pair=item['pair'],case=case,role=item['role'],
                reporting_gates_passed=quality if not functional else True,functional_only=functional,
                host_before=before,host_after=host(),raw_evidence=str(directory),
                server_manifest=config['roles'][item['role']],wire_sha256=attachment['manifest']['binary']['sha256'])
            require(row['final_state_verified'] and (case['mode']=='memory' or row['reopen_verified']),'state/reopen verification failed')
            require(row['resp_version']==case['resp_version'] and row['pipeline']==case['pipeline'],'case geometry drift')
            save(directory/'row.json',row)
            stream.write(json.dumps(row)+'\n');stream.flush();rows.append(row)
            inherited.progress('cell-finished',ordinal=item['ordinal'],role=item['role'],case=case['label'],quality=row['reporting_gates_passed'])
    require(len(rows)==len(expected),'missing completed rows')
    if config['kind']!='smoke':
        aa=json.loads(a.aa_summary.read_text()) if a.aa_summary else None
        require(config['kind']=='aa' or aa is not None,'AB requires its exact AA summary')
        summary=summarize(rows,config,aa)
        save(output/'paired-summary.json',summary)
    save(output/'completion.json',dict(complete=True,rows=len(rows),host_after=host(),
        aa_bounds_failure_policy='continue declared AB, retain data, mark affected case diagnostic; parent overall status stays non-green'))
    return 0


if __name__=='__main__':
    def interrupted(signum,_frame):raise InterruptedError('panel interrupted; preserve raw data and owned-process cleanup')
    signal.signal(signal.SIGTERM,interrupted)
    signal.signal(signal.SIGINT,interrupted)
    raise SystemExit(main())
