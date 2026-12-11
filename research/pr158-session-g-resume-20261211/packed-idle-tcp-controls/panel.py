#!/usr/bin/env python3
"""Six immutable KV-only TCP controls; reuse existing full-feature products.

Plan-only unless --execute. No compilation, product edit, original-panel rerun,
or result-dependent workload selection. The companion preflight is read-only.
"""
import argparse
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import signal
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
CONTRACT_SHA = '91b239c43b2cda3a0d1f48edb1949067a4c3d3bf2d418c41334e6214ff28847a'


def require(value, message):
    if not value:
        raise RuntimeError(message)


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def contract():
    require(digest(HERE / 'contract.json') == CONTRACT_SHA, 'Frozen six-cell contract changed')
    return json.loads((HERE / 'contract.json').read_text())


def cells(c):
    return [(surface, mode, workload) for surface in c['surfaces']
            for mode in c['modes'] for workload in c['workloads']]


def reference(c):
    path = (HERE / c['reference_controller']['path']).resolve()
    require(digest(path) == c['reference_controller']['sha256'], 'Frozen eighteen-cell helper changed')
    require(digest(path.with_name('contract.json')) == c['reference_controller']['contract_sha256'],
            'Frozen eighteen-cell contract changed')
    spec = importlib.util.spec_from_file_location('g_idle_tcp_reference', path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module, module.contract()


def verify_inputs(shared_run, repo, c):
    """Only code/hash/Git-object reads, never product or experiment execution."""
    identity_path = HERE / 'implementation-manifest.json'
    identity = json.loads(identity_path.read_text())
    require(identity['contract_sha256'] == CONTRACT_SHA, 'Implementation was bound to a different contract')
    for name, expected in identity['files_sha256'].items():
        require(digest(HERE / name) == expected, 'Prepared implementation changed: ' + name)
    base, inherited = reference(c)
    common = ('products', 'profile', 'core_features', 'server_features', 'compiler_environment',
              'pairs', 'seed', 'pair_order', 'aa_ms', 'ab_ms', 'minimum_samples', 'maximum_samples',
              'max_ms', 'warmup_batches', 'points', 'wal_mib', 'stage_timeout_seconds',
              'invocation_timeout_seconds', 'aa_bounds', 'main_builder_sha256',
              'protocol_contract_sha256', 'shared_runner_commit', 'shared_runner_sha256',
              'wal_proof_base', 'wal_proof_protected_paths')
    require(all(c[name] == inherited[name] for name in common), 'Common controls contract changed')
    # The reference's self hashes are checked against its own unchanged contract.
    # No manuscript/result field or raw build manifest is relabelled for TCP.
    shared, source_identity = base.verify_inputs(shared_run, repo, inherited)
    require(c['surfaces'] == ['tcp'] and c['modes'] == ['memory', 'write', 'sync']
            and c['workloads'] == ['kv-get', 'kv-set'] and len(cells(c)) == 6, 'Fixed idle TCP roster changed')
    return base, inherited, shared, dict(implementation_manifest_sha256=digest(identity_path),
        shared_inputs=source_identity, no_product_execution=True, no_performance_result_selection=True)


def validate_main(base, protocol_output, inherited):
    return base.validate_main(protocol_output, inherited)


def run_stage(base, argv, cwd, output, timeout):
    return base.run_stage(argv, cwd, output, timeout)


def summarize(base, rows, c):
    # This is the previously reviewed fixed-pair, null-preserving calculation.
    return base.summarize(rows, c)


def audit_stage(base, path, shape, phase, c, manifests, shared, affinity):
    """TCP-specific raw audit: common wire driver, selected server, KV only."""
    plan = json.loads((path / 'plan.json').read_text())
    args = plan['arguments']
    rows = [json.loads(line) for line in (path / 'runs.jsonl').read_text().splitlines()]
    schedule = [[block, role, list(shape)] for block, pair in enumerate(c['pair_order']) for role in pair]
    require(plan['schedule'] == schedule and len(rows) == 8, 'Incomplete or changed TCP schedule')
    expected_args = {'surfaces': ['tcp'], 'modes': [shape[1]], 'workloads': [shape[2]],
                     'seed': c['seed'], 'blocks': 4, 'ms': c[phase + '_ms'],
                     'min_samples': c['minimum_samples'], 'max_samples': c['maximum_samples'],
                     'max_ms': c['max_ms'], 'warmup_batches': c['warmup_batches'], 'points': c['points'],
                     'max_wal_mib': c['wal_mib'], 'wal_bound_profile': 'source-v1',
                     'timeout': c['invocation_timeout_seconds'], 'server_cpus': affinity['server'],
                     'client_cpus': affinity['client'], 'allow_debug': False}
    require(all(args[k] == v for k, v in expected_args.items()), 'TCP runner options differ from frozen contract')
    require(plan['runner_sha256'] == c['shared_runner_sha256']['run.py']
            and plan['driver_sha256'] == c['shared_runner_sha256']['driver.rs']
            and plan['helper_sha256'] == c['shared_runner_sha256']['../pr158_performance/run.py'],
            'Actual runner/driver/helper source association changed')
    for role in ('control', 'candidate'):
        source_role = 'baseline' if role == 'control' or phase == 'aa' else 'candidate'
        require(plan['manifests'][role] == manifests[source_role], 'Original TCP server manifest changed')
    # The pinned runner selects its first role's wire-driver for ALL TCP arms.
    wire = manifests['baseline']['binaries']['wire-driver']
    expected_batch = 1 if shape[2] == 'kv-get' else 2
    setup, batch_bound = shared.bounds(shape[2], c['points'], 'source-v1')
    budget = c['wal_mib'] * 1024 * 1024
    cap = c['maximum_samples']
    if shape[1] != 'memory' and batch_bound:
        cap = min(cap, max(1, (budget - setup - c['warmup_batches'] * batch_bound) // batch_bound))
    bindings, reopens = [], 0
    for row, scheduled in zip(rows, schedule, strict=True):
        require([row['block'], row['role'], [row[k] for k in ('surface', 'mode', 'workload')]] == scheduled,
                'Actual TCP raw order or workload changed')
        m = plan['manifests'][row['role']]
        require(row['source'] == m['source'] and row['profile'] == c['profile'], 'Actual source/profile changed')
        require(row['driver_sha256'] == wire['sha256'], 'TCP arms did not use the same baseline wire ELF')
        command = row['command']
        require(len(command) == 5 and command[0] == wire['path'] and command[1] == 'tcp'
                and 0 < int(command[2]) < 65536 and command[3:] == [shape[2], str(c[phase + '_ms'])],
                'Actual TCP client command differs')
        require(row['effective_mode'] == shape[1] and row['final_state_verified'] and not row['debug_assertions'],
                'Wrong durability mode or failed business oracle')
        require(row['samples'] > 0 and row['seconds'] > 0 and row['batch_commands'] == expected_batch,
                'Invalid samples/duration/KV batch width')
        require(row['commands'] == row['primary_commands'] == row['samples'] * expected_batch
                and row['completed_batches'] == row['samples'] + c['warmup_batches'], 'KV denominators changed')
        require(row['maximum_samples'] == cap and row['samples'] <= cap, 'Source-v1 maximum sample cap changed')
        require(row['minimum_samples_met'] == (row['samples'] >= c['minimum_samples'])
                and row['time_target_met'] == (row['seconds'] >= c[phase + '_ms'] / 1000)
                and row['p99_reportable'] == (row['samples'] >= 1000), 'Sample/time/P99 flags changed')
        before, after = row['process_sample_before'], row['process_sample_after']
        require(row['cpu_total_ns'] == after['cpu_ns'] - before['cpu_ns'] >= 0, 'Server CPU delta changed')
        for metric, value in [('commands_per_second', row['commands'] / row['seconds']),
                              ('primary_commands_per_second', row['primary_commands'] / row['seconds']),
                              ('cpu_ns_per_command', row['cpu_total_ns'] / row['commands']),
                              ('cpu_ns_per_primary_command', row['cpu_total_ns'] / row['primary_commands'])]:
            require(math.isclose(row[metric], value, rel_tol=1e-12, abs_tol=0), 'Independent TCP metric differs: ' + metric)
        for metric in ('rss_kib', 'pss_kib', 'peak_rss_kib'):
            require(row[metric] == after[metric], 'Server memory association changed: ' + metric)
        hist = Path(row['histogram'])
        require(hist.resolve().is_relative_to(path.resolve()) and digest(hist) == row['histogram_sha256'],
                'Actual histogram path/hash changed')
        local = json.loads(hist.with_name('result.json').read_text())
        require(local == row, 'Raw invocation result differs from JSONL row')
        bins = [tuple(map(int, line.split())) for line in hist.read_text().splitlines()]
        require(all(n > 0 and upper >= 0 for upper, n in bins)
                and all(a[0] < b[0] for a, b in zip(bins, bins[1:]))
                and sum(n for _, n in bins) == row['samples'], 'Complete unique histogram count differs')
        for percentile in (50, 99):
            rank = (row['samples'] * percentile + 99) // 100
            for upper, count in bins:
                rank -= count
                if rank <= 0:
                    require(upper / 1000 == row[f'p{percentile}_us'], 'Independent TCP quantile differs')
                    break
        require(row['wal_bound_profile'] == 'source-v1'
                and (row['wal_setup_bound'], row['wal_bound_per_batch']) == (setup, batch_bound), 'WAL proof profile changed')
        if shape[1] != 'memory':
            require(8 <= row['wal_file_bytes'] <= min(budget, setup + batch_bound * row['completed_batches']),
                    'WAL source bound/budget violated')
            require(row['reopen'] == {'reopen_verified': True, 'final_checksum': row['final_checksum']},
                    'Actual server reopen differs from final acknowledged state')
            reopens += 1
        else:
            require(row['reopen'] is None and row['wal_file_bytes'] is None, 'Memory cell has persistent state')
        bindings.append({'block': row['block'], 'role': row['role'], 'server_receipt': m['binaries']['server'],
                         'common_wire_receipt': wire, 'binding_evidence': 'pinned runner verifies and launches these paths; no independent /proc/exe receipt',
                         'raw_result': str(hist.with_name('result.json')), 'samples': row['samples']})
    result = summarize(base, rows, c)
    recorded = json.loads((path / 'summary.json').read_text())
    require(len(recorded) == 1 and recorded[0]['ratios'] == result['ratios']
            and recorded[0]['paired_medians'] == result['paired_medians'], 'Shared/independent TCP summary differs')
    return {'surface': 'tcp', 'mode': shape[1], 'workload': shape[2], 'phase': phase,
            'raw_rows': len(rows), 'reopens': reopens, 'raw_sha256': digest(path / 'runs.jsonl'),
            'server_and_wire_bindings': bindings, 'cpu_memory_scope': c['resources'], **result}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('repo', 'shared-run', 'protocol-output', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--server-cpus', required=True)
    parser.add_argument('--client-cpus', required=True)
    parser.add_argument('--lock', type=Path, default=Path('/workspace/scratch/pr158-coordination/heavy.lock'))
    parser.add_argument('--lock-fd', type=int)
    parser.add_argument('--execute', action='store_true')
    a = parser.parse_args()
    c = contract()
    for name in ('repo', 'shared_run', 'protocol_output', 'output'):
        setattr(a, name, getattr(a, name).resolve())
    require(not a.output.exists() and not a.output.is_relative_to(a.repo)
            and not a.output.is_relative_to(a.protocol_output), 'Use a new independent output directory')
    a.output.mkdir(parents=True)
    base, inherited = reference(c)
    report = {'schema': 'pr158.g.packed-idle-tcp-controls.v1', 'complete': False, 'status': 'preparing',
              'started': base.now(), 'contract': c, 'contract_sha256': CONTRACT_SHA,
              'cells': cells(c), 'stages': [], 'no_automatic_adoption': True,
              'selection_policy': c['selection_policy'], 'idle_definition': c['idle_definition'],
              'resource_scope': c['resources']}
    base.save(a.output / 'result.json', report)
    previous = signal.getsignal(signal.SIGTERM)
    def interrupted(signum, frame):
        raise InterruptedError('Controller terminated; preserve partial and drain owned process group')
    signal.signal(signal.SIGTERM, interrupted)
    try:
        base, inherited, shared, identity = verify_inputs(a.shared_run, a.repo, c)
        report['input_identity'] = identity
        affinity = {'server': shared.base.cpu_set(a.server_cpus), 'client': shared.base.cpu_set(a.client_cpus)}
        require(not set(affinity['server']) & set(affinity['client'])
                and set(affinity['server'] + affinity['client']) <= os.sched_getaffinity(0), 'Unavailable/overlapping server/client CPU masks')
        report['cpu_sets'] = affinity
        if not a.execute:
            report.update(status='plan_only', not_product_or_performance_validation=True)
            return
        with base.exclusive(a.lock, a.lock_fd) as lock:
            report['cooperative_exclusive_lock'] = lock
            manifests, original = validate_main(base, a.protocol_output, inherited)
            report['main_artifacts'] = original
            report['input_identity']['no_product_execution'] = False
            report['status'] = 'running'
            deadline = time.monotonic() + c['overall_budget_seconds']
            storage = a.output / 'storage'
            storage.mkdir()
            for shape in cells(c):
                aa_passed = False
                for phase in ('aa', 'ab'):
                    name = phase + '-' + '-'.join(shape)
                    if phase == 'ab' and not aa_passed:
                        report['stages'].append({'name': name, 'phase': phase, 'shape': shape, 'skipped': True,
                                                'reason': 'This completed AA cell failed; no AB attribution and no retry'})
                        base.save(a.output / 'result.json', report)
                        continue
                    remaining = deadline - time.monotonic()
                    require(remaining > 0, 'Frozen overall budget exhausted; retain partial/untested cells')
                    candidate = 'baseline' if phase == 'aa' else 'candidate'
                    path = a.output / 'runs' / name
                    path.parent.mkdir(exist_ok=True)
                    argv = [sys.executable, a.shared_run,
                            '--role', 'control=' + str(a.protocol_output / 'builds/baseline/manifest.json'),
                            '--role', 'candidate=' + str(a.protocol_output / 'builds' / candidate / 'manifest.json'),
                            '--output', path, '--storage', storage,
                            '--server-cpus', a.server_cpus, '--client-cpus', a.client_cpus,
                            '--surfaces', 'tcp', '--modes', shape[1], '--workloads', shape[2],
                            '--blocks', c['pairs'], '--seed', c['seed'], '--ms', c[phase + '_ms'],
                            '--min-samples', c['minimum_samples'], '--max-samples', c['maximum_samples'],
                            '--max-ms', c['max_ms'], '--warmup-batches', c['warmup_batches'],
                            '--max-wal-mib', c['wal_mib'], '--wal-bound-profile', 'source-v1',
                            '--points', c['points'], '--timeout', c['invocation_timeout_seconds']]
                    command_dir = a.output / 'commands' / name
                    run_stage(base, argv, a.output, command_dir, min(c['stage_timeout_seconds'], remaining))
                    result = audit_stage(base, path, shape, phase, c, manifests, shared, affinity)
                    result['controller_receipts'] = {n: {'sha256': digest(command_dir / n), 'bytes': (command_dir / n).stat().st_size}
                                                     for n in ('command.json', 'result.json', 'stdout', 'stderr')}
                    report['stages'].append({'name': name, **result})
                    if phase == 'aa':
                        aa_passed = result['aa_passed']
                    base.save(a.output / 'result.json', report)
                    print(json.dumps({'stage': name, 'valid': result['valid'],
                                      'aa_passed': result['aa_passed'] if phase == 'aa' else None,
                                      'paired_medians': result['paired_medians']}), flush=True)
            report['complete'] = True
            report['status'] = 'complete_with_inconclusive_cells' if any(
                s.get('skipped') or s.get('valid') is False for s in report['stages']) else 'complete'
    except BaseException as error:
        report.update(status='failed', failure={'type': type(error).__name__, 'message': str(error)})
        (a.output / 'failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        report['finished'] = base.now()
        base.save(a.output / 'result.json', report)
        signal.signal(signal.SIGTERM, previous)


if __name__ == '__main__':
    main()
