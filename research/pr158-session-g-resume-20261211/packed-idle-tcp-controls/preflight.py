#!/usr/bin/env python3
"""Read-only identities and synthetic six-cell/TCP audit, no product process."""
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

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('g_idle_tcp_panel', HERE / 'panel.py')
panel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(panel)


def synthetic_tcp_stage(directory, mode, workload, c, base, shared, cpus):
    """Small fabricated receipts exercise the real TCP auditor, not a server."""
    directory.mkdir()
    manifest = {'source': {'head': c['products']['baseline']}, 'profile': c['profile'],
                'binaries': {'wire-driver': {'path': '/not-executed/common-wire', 'sha256': 'a' * 64},
                             'server': {'path': '/not-executed/full-server', 'sha256': 'b' * 64}}}
    manifests = {'baseline': manifest, 'candidate': manifest}
    shape = ('tcp', mode, workload)
    affinity = {'server': [cpus[0]], 'client': [cpus[1]]}
    args = {'surfaces': ['tcp'], 'modes': [mode], 'workloads': [workload], 'seed': c['seed'], 'blocks': 4,
            'ms': c['aa_ms'], 'min_samples': 1000, 'max_samples': c['maximum_samples'], 'max_ms': 15000,
            'warmup_batches': 4, 'points': 1024, 'max_wal_mib': 512, 'wal_bound_profile': 'source-v1',
            'timeout': c['invocation_timeout_seconds'], 'server_cpus': affinity['server'],
            'client_cpus': affinity['client'], 'allow_debug': False}
    schedule = [[i, role, list(shape)] for i, pair in enumerate(c['pair_order']) for role in pair]
    plan = {'arguments': args, 'schedule': schedule, 'manifests': {'control': manifest, 'candidate': manifest},
            'runner_sha256': c['shared_runner_sha256']['run.py'], 'driver_sha256': c['shared_runner_sha256']['driver.rs'],
            'helper_sha256': c['shared_runner_sha256']['../pr158_performance/run.py']}
    (directory / 'plan.json').write_text(json.dumps(plan))
    setup, batch_bound = shared.bounds(workload, 1024, 'source-v1')
    cap = c['maximum_samples'] if mode == 'memory' or not batch_bound else (512 * 1024 * 1024 - setup - 4 * batch_bound) // batch_bound
    rows = []
    for ordinal, (block, role, _) in enumerate(schedule):
        invocation = directory / str(ordinal)
        invocation.mkdir()
        histogram = invocation / 'histogram.txt'
        histogram.write_text('1000000 1000\n')
        commands = 1000 * (1 if workload == 'kv-get' else 2)
        before = {'cpu_ns': 0, 'rss_kib': 1000, 'pss_kib': 800, 'peak_rss_kib': 1000}
        after = dict(before, cpu_ns=100000000)
        row = {'block': block, 'role': role, 'surface': 'tcp', 'mode': mode, 'effective_mode': mode,
               'workload': workload, 'source': manifest['source'], 'profile': c['profile'],
               'driver_sha256': 'a' * 64, 'command': ['/not-executed/common-wire', 'tcp', '12345', workload, '1000'],
               'samples': 1000, 'seconds': 1.0, 'batch_commands': commands // 1000, 'commands': commands,
               'primary_commands': commands, 'completed_batches': 1004, 'maximum_samples': cap,
               'final_state_verified': True, 'debug_assertions': False, 'minimum_samples_met': True,
               'time_target_met': True, 'p99_reportable': True, 'process_sample_before': before,
               'process_sample_after': after, 'cpu_total_ns': 100000000,
               'commands_per_second': float(commands), 'primary_commands_per_second': float(commands),
               'cpu_ns_per_command': 100000000 / commands, 'cpu_ns_per_primary_command': 100000000 / commands,
               'rss_kib': 1000, 'pss_kib': 800, 'peak_rss_kib': 1000, 'p50_us': 1000.0, 'p99_us': 1000.0,
               'histogram': str(histogram), 'histogram_sha256': panel.digest(histogram),
               'wal_bound_profile': 'source-v1', 'wal_setup_bound': setup, 'wal_bound_per_batch': batch_bound,
               'wal_file_bytes': None if mode == 'memory' else 8 + batch_bound * 1004,
               'final_checksum': 7, 'reopen': None if mode == 'memory' else {'reopen_verified': True, 'final_checksum': 7}}
        (invocation / 'result.json').write_text(json.dumps(row))
        rows.append(row)
    (directory / 'runs.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in rows))
    (directory / 'summary.json').write_text(json.dumps(shared.summarize(rows, ['control', 'candidate'])))
    result = panel.audit_stage(base, directory, shape, 'aa', c, manifests, shared, affinity)
    panel.require(result['aa_passed'] and result['reopens'] == (0 if mode == 'memory' else 8), 'synthetic TCP schema audit')
    rows[0]['driver_sha256'] = 'c' * 64
    (directory / 'runs.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in rows))
    try:
        panel.audit_stage(base, directory, shape, 'aa', c, manifests, shared, affinity)
    except RuntimeError as exc:
        panel.require('same baseline wire ELF' in str(exc), 'wrong synthetic failure')
    else:
        raise AssertionError('different client ELF was accepted')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--shared-run', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    a = parser.parse_args()
    c = panel.contract()
    base, inherited, shared, identity = panel.verify_inputs(a.shared_run, a.repo, c)
    checks = []
    def check(value, label):
        panel.require(value, label)
        checks.append(label)
    check(panel.cells(c) == [('tcp', mode, workload) for mode in ('memory', 'write', 'sync')
                            for workload in ('kv-get', 'kv-set')], 'exact six source-selected KV-only TCP cells')
    check(c['pairs'] == 4 and c['aa_ms'] == 1000 and c['ab_ms'] == 1500
          and c['minimum_samples'] == 1000 and c['max_ms'] == 15000, 'unchanged timing and sample contract')
    check(c['aa_bounds'] == inherited['aa_bounds'], 'unchanged five-metric AA gates')
    rng, order = random.Random(c['seed']), []
    for _ in range(c['pairs']):
        one_case = [('tcp', 'memory', 'kv-get')]
        rng.shuffle(one_case)
        roles = ['control', 'candidate']
        rng.shuffle(roles)
        order.append(roles)
    check(order == c['pair_order'], 'actual runner balanced AB/BA/AB/BA schedule')
    check(6 * 4 * 2 * (1000 + 1500) / 1000 == 120, 'all requested timed windows total 120 seconds')
    rows = [dict(block=i, role=role, surface='tcp', mode='memory', workload='kv-get',
                 minimum_samples_met=True, time_target_met=True, p99_reportable=True,
                 **{field: 100.0 for field in base.FIELDS}) for i in range(4) for role in ('control', 'candidate')]
    check(panel.summarize(base, rows, c)['aa_passed'], 'equal synthetic AA passes')
    for metric, candidate_value in [('commands_per_second', 94.0), ('cpu_ns_per_command', 106.0),
                                     ('p99_us', 116.0), ('rss_kib', 106.0), ('pss_kib', 106.0)]:
        changed = copy.deepcopy(rows)
        for row in changed:
            if row['role'] == 'candidate':
                row[metric] = candidate_value
        result = panel.summarize(base, changed, c)
        check(metric in result['aa_failed_metrics'] and metric in result['adverse_metrics_if_valid_ab'],
              'unfavorable ' + metric + ' retained')
    bad = copy.deepcopy(rows)
    bad[0]['cpu_ns_per_command'] = 0
    result = panel.summarize(base, bad, c)
    check(not result['valid'] and result['paired_medians']['cpu_ns_per_command'] is None
          and len(result['ratios']['cpu_ns_per_command']) == 4, 'zero CPU preserves all pairs and makes metric unknown')
    recorded = shared.summarize(bad, ['control', 'candidate'])[0]
    check(recorded['ratios'] == result['ratios'] and recorded['paired_medians'] == result['paired_medians'],
          'corrected shared runner agrees on null-preserving ratios')
    bad = copy.deepcopy(rows)
    bad[-1]['time_target_met'] = False
    check(not panel.summarize(base, bad, c)['valid'], 'short window is inconclusive, not retried')
    try:
        panel.summarize(base, rows[:-1], c)
    except RuntimeError:
        checks.append('missing pair rejected')
    else:
        raise AssertionError('missing pair accepted')
    check(shared.bounds('kv-get', 1024, 'source-v1') == (8192, 0)
          and shared.bounds('kv-set', 1024, 'source-v1') == (1048576, 256), 'exact inherited KV WAL source proof')
    check((512 * 1024 * 1024 - 1048576 - 4 * 256) // 256 == 2093052, 'unchanged persistent KV SET cap')
    check('server process only' in c['resources']['timed_cpu'] and c['resources']['client'].startswith('exact baseline'),
          'TCP server-only resource scope and one common wire driver are explicit')
    # Exercise the actual plan-only CLI. Runtime artifact acceptance and process
    # launching are mocked to fail if mistakenly entered, rather than skipped.
    cpus = sorted(os.sched_getaffinity(0))
    check(len(cpus) >= 2, 'two available logical CPUs for nonexecuting plan')
    with tempfile.TemporaryDirectory(prefix='idle-tcp-plan-', dir=a.output.parent) as temporary:
        synthetic_tcp_stage(Path(temporary) / 'synthetic-memory-get', 'memory', 'kv-get', c, base, shared, cpus)
        synthetic_tcp_stage(Path(temporary) / 'synthetic-sync-set', 'sync', 'kv-set', c, base, shared, cpus)
        checks.append('synthetic Memory GET and Sync SET exercise full raw TCP audit and wrong-wire rejection')
        destination = Path(temporary) / 'plan'
        argv = ['panel.py', '--repo', str(a.repo), '--shared-run', str(a.shared_run),
                '--protocol-output', str(Path(temporary) / 'not-read'), '--output', str(destination),
                '--server-cpus', str(cpus[0]), '--client-cpus', str(cpus[1])]
        with mock.patch.object(sys, 'argv', argv), \
                mock.patch.object(panel, 'validate_main', side_effect=AssertionError('unexpected product validation')) as validation, \
                mock.patch.object(panel, 'run_stage', side_effect=AssertionError('unexpected product execution')) as execution:
            panel.main()
            result = json.loads((destination / 'result.json').read_text())
            check(not validation.called and not execution.called and result['status'] == 'plan_only' and not result['stages'],
                  'actual plan-only CLI never reads experiment products or runs workloads')
    report = {'schema': 'pr158.g.packed-idle-tcp-controls.preflight.v1', 'passed': True, 'checks': checks,
              'contract_sha256': panel.CONTRACT_SHA, 'implementation_manifest_sha256': panel.digest(HERE / 'implementation-manifest.json'),
              'identity': identity, 'affinity_cpus': cpus, 'not_correctness_or_performance_evidence': True,
              'no_builds_or_workloads_executed': True, 'actual_elf_acceptance_deferred_to_execute': True,
              'finished_utc': base.now()}
    a.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'passed': True, 'checks': len(checks), 'no_builds_or_workloads_executed': True}))


if __name__ == '__main__':
    main()
