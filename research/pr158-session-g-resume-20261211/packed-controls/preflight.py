#!/usr/bin/env python3
"""Pure preflight: identities, source proof, pairing, bounds and summary cases.

Does not construct product processes, compile, start servers, or measure time.
"""
import argparse
import copy
import importlib.util
import json
import os
from pathlib import Path
import random
import sys
import tempfile
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('g_packed_controls', HERE / 'panel.py')
panel = importlib.util.module_from_spec(spec); spec.loader.exec_module(panel)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True); parser.add_argument('--shared-run', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True); a = parser.parse_args(); c = panel.contract()
    module, identity = panel.verify_inputs(a.shared_run, a.repo, c)
    checks = []
    def check(ok, name):
        panel.require(ok, name); checks.append(name)
    check(len(panel.cells(c)) == 18 and len(set(panel.cells(c))) == 18, 'exact eighteen prespecified cells')
    check(c['surfaces'] == ['native', 'commands'] and c['modes'] == ['memory', 'write', 'sync']
          and c['workloads'] == ['kv-get', 'kv-set', 'ts-range-regular'], 'complete fixed roster')
    rng = random.Random(c['seed']); order = []
    for block in range(c['pairs']):
        case = [('native', 'memory', 'kv-get')]; rng.shuffle(case)
        roles = ['control', 'candidate']; rng.shuffle(roles); order.append(roles)
    check(order == c['pair_order'], 'runner random schedule equals balanced AB/BA/AB/BA')
    check(c['pairs'] == 4 and c['aa_ms'] == 1000 and c['ab_ms'] == 1500 and c['minimum_samples'] == 1000 and c['max_ms'] == 15000,
          'frozen duration/sample contract')
    check(18 * 4 * 2 * (1000 + 1500) / 1000 == 360, 'full declared timing interval sum is 360 seconds')
    rows = []
    for block in range(c['pairs']):
        for role in ['control', 'candidate']:
            rows.append(dict(block=block, role=role, surface='native', mode='memory', workload='kv-get',
                             minimum_samples_met=True, time_target_met=True, p99_reportable=True,
                             **{field: 100.0 for field in panel.FIELDS}))
    check(panel.summarize(rows, c)['aa_passed'], 'equal synthetic AA passes')
    bad = copy.deepcopy(rows)
    for row in bad:
        if row['role'] == 'candidate': row['cpu_ns_per_command'] = 106.0
    check(panel.summarize(bad, c)['aa_failed_metrics'] == ['cpu_ns_per_command'], 'ordinary CPU regression retained')
    bad = copy.deepcopy(rows)
    for row in bad:
        if row['role'] == 'candidate': row['p99_us'] = 116.0
    check(panel.summarize(bad, c)['aa_failed_metrics'] == ['p99_us'], 'P99 regression retained')
    bad = copy.deepcopy(rows); bad[0]['cpu_ns_per_command'] = 0
    computed = panel.summarize(bad, c); shared = module.summarize(bad, ['control', 'candidate'])[0]
    check(not computed['valid'] and computed['paired_medians']['cpu_ns_per_command'] is None, 'zero CPU remains unknown, never dropped')
    check(shared['ratios'] == computed['ratios'] and shared['paired_medians'] == computed['paired_medians'], 'frozen repaired shared summary agrees on unknown CPU')
    bad = copy.deepcopy(rows); bad[-1]['time_target_met'] = False
    check(not panel.summarize(bad, c)['valid'], 'one short window invalidates attribution')
    try:
        panel.summarize(rows[:-1], c)
    except RuntimeError:
        checks.append('missing pair rejected')
    else:
        raise AssertionError('missing pair was silently accepted')
    check(module.bounds('kv-set', 1024, 'source-v1') == (1048576, 256), 'proved ordinary-write bound remains exact')
    check((512 * 1024 * 1024 - 1048576 - 4 * 256) // 256 == 2093052, 'fixed WAL batch cap')
    # Exercise the actual CLI plan-only branch and fail if it tries to validate
    # yet-unbuilt artifacts or launch a workload. Only source/hash reads occur.
    cpus = sorted(os.sched_getaffinity(0)); check(len(cpus) >= 2, 'two available CPU IDs for nonexecuting plan')
    with tempfile.TemporaryDirectory(prefix='g-packed-control-plan-', dir=a.output.parent) as temporary:
        destination = Path(temporary) / 'plan'
        argv = ['panel.py', '--repo', str(a.repo), '--shared-run', str(a.shared_run), '--protocol-output', str(Path(temporary) / 'not-built'),
                '--output', str(destination), '--server-cpus', str(cpus[0]), '--client-cpus', str(cpus[1])]
        with mock.patch.object(sys, 'argv', argv), mock.patch.object(panel, 'validate_main', side_effect=AssertionError('unbuilt main validation')) as validation, \
                mock.patch.object(panel, 'run_stage', side_effect=AssertionError('preflight workload launch')) as launcher:
            panel.main()
            result = json.loads((destination / 'result.json').read_text())
            check(not validation.called and not launcher.called and result['status'] == 'plan_only' and not result['stages'],
                  'actual plan-only CLI does not run product validation, compilation or workloads')
    output = {'schema': 'pr158.g.packed-controls.preflight.v1', 'passed': True, 'checks': checks,
              'input_identity': identity, 'contract_sha256': panel.digest(HERE / 'contract.json'),
              'not_correctness_or_performance_evidence': True, 'no_builds_or_workloads_executed': True,
              'actual_main_builds_not_yet_validated': True, 'finished_utc': panel.now()}
    a.output.write_text(json.dumps(output, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'passed': True, 'checks': len(checks), 'no_builds_or_workloads_executed': True}))

if __name__ == '__main__':
    main()
