#!/usr/bin/env python3
"""Thin, frozen ordinary-path controls for Native TimeSeries packed transport.

Reuses the exact existing Session G runner/driver. No compilation, product edits,
smoke timings, candidate selection, automatic retries, or manifest rewrites.
"""
import argparse
import contextlib
from datetime import datetime, timezone
import fcntl
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import signal
import statistics
import subprocess
import sys
import time
import traceback

HERE = Path(__file__).resolve().parent
FIELDS = ['commands_per_second', 'primary_commands_per_second', 'cpu_ns_per_command',
          'p99_us', 'rss_kib', 'pss_kib']

def require(value, message):
    if not value:
        raise RuntimeError(message)

def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def now():
    return datetime.now(timezone.utc).isoformat()

def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n')

def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args], timeout=90)

def contract():
    return json.loads((HERE / 'contract.json').read_text())

def cells(c):
    return [(surface, mode, workload) for surface in c['surfaces']
            for mode in c['modes'] for workload in c['workloads']]

def verify_inputs(shared_run, repo, c):
    """Read-only identities and WAL-proof inheritance; no product execution."""
    for name, expected in c['preparation_sha256'].items():
        require(digest(HERE / name) == expected, 'Prepared controller changed: ' + name)
    shared_run = shared_run.resolve()
    root = shared_run.parent
    paths = {'run.py': shared_run, 'driver.rs': root / 'driver.rs',
             'wal-bound-proof.md': root / 'wal-bound-proof.md',
             '../pr158_performance/run.py': root.parent / 'pr158_performance/run.py'}
    for name, path in paths.items():
        require(digest(path) == c['shared_runner_sha256'][name], 'Shared input identity changed: ' + name)
    require(digest(repo / 'tools/redis_compat/pr158_session_g/driver.rs') == c['shared_runner_sha256']['driver.rs'],
            'Main builder driver differs: do not relabel or amend its manifest')
    require(digest(repo / 'tools/redis_compat/pr158_session_g/build.py') == c['main_builder_sha256'], 'Main builder changed')
    require(digest(repo / 'tools/redis_compat/pr158_native_ts/contract.json') == c['protocol_contract_sha256'], 'Main protocol contract changed')
    proof = {}
    for path in c['wal_proof_protected_paths']:
        expected = git(repo, 'rev-parse', c['wal_proof_base'] + ':' + path).decode().strip()
        values = {role: git(repo, 'rev-parse', sha + ':' + path).decode().strip() for role, sha in c['products'].items()}
        require(all(value == expected for value in values.values()), 'Source-v1 proof changed: ' + path)
        proof[path] = {'proof_base_object': expected, 'arm_objects': values}
    spec = importlib.util.spec_from_file_location('frozen_g_controls_runner', shared_run)
    module = importlib.util.module_from_spec(spec); spec.loader.exec_module(module)
    require(module.bounds('kv-set', c['points'], 'source-v1') == (1048576, 256), 'Frozen KV WAL bound changed')
    require(module.bounds('kv-get', c['points'], 'source-v1') == (8192, 0), 'Frozen read WAL bound changed')
    require(module.bounds('ts-range-regular', c['points'], 'source-v1') == (25182208, 0), 'Frozen TS read/setup bound changed')
    return module, {'shared_inputs': {name: {'path': str(path), 'sha256': digest(path)} for name, path in paths.items()},
                    'wal_proof_inheritance': proof, 'no_product_execution': True}

def validate_main(protocol_output, c):
    """Use original receipts and explicit relocated sources; never rewrite them."""
    report = json.loads((protocol_output / 'result.json').read_text())
    require(report.get('complete') is True and not report.get('failure'), 'Main protocol study must have finished successfully before controls')
    require(report['baseline_commit'] == c['products']['baseline'] and report['candidate_commit'] == c['products']['candidate'], 'Wrong protocol arms')
    require(report['contract_sha256'] == c['protocol_contract_sha256'], 'Actual protocol contract differs')
    receipt = json.loads((protocol_output / 'harness-manifest.json').read_text())
    for path, item in receipt.items():
        file = protocol_output / 'harness' / path
        require(file.stat().st_size == item['bytes'] and digest(file) == item['sha256'], 'Frozen main harness changed: ' + path)
    require(receipt['tools/redis_compat/pr158_session_g/driver.rs']['sha256'] == c['shared_runner_sha256']['driver.rs'], 'Actual builder driver differs')
    require(receipt['tools/redis_compat/pr158_session_g/build.py']['sha256'] == c['main_builder_sha256'], 'Actual builder bytes differ')
    manifests, sources, original_paths = {}, {}, set()
    for role, expected_sha in c['products'].items():
        path = protocol_output / 'builds' / role / 'manifest.json'; original = report['builds'][role]
        require(path.resolve() == Path(original['manifest']).resolve() and digest(path) == original['sha256'], 'Raw build receipt changed or relabelled')
        m = json.loads(path.read_text()); source = Path(report['relocations'][role]['validation_source'])
        require(m['repository'] == report['relocations'][role]['original_build_repository'], 'Missing explicit source relocation')
        original_paths.add(m['repository'])
        require(m['complete'] and not m['native_only'] and m['reused_cargo_json'] is None, 'Not the declared full build')
        require(m['source']['head'] == expected_sha and git(source, 'rev-parse', 'HEAD').decode().strip() == expected_sha, 'Relocated source SHA differs')
        require(m['source']['tree'] == git(source, 'rev-parse', 'HEAD^{tree}').decode().strip(), 'Relocated tree differs')
        require(subprocess.run(['git', '-C', str(source), 'diff', '--quiet', 'HEAD'], timeout=90).returncode == 0, 'Relocated source has tracked changes')
        require(not git(source, 'ls-files', '--others', '--exclude-standard', '-z') and not m['source']['untracked'], 'Relocated source has untracked files')
        require(m['source']['diff_sha256'] == hashlib.sha256(b'').hexdigest(), 'Arm was not an exact clean source')
        source_manifest = source / 'docs/convergence/source-manifest.json'
        require(digest(source_manifest) == hashlib.sha256(git(source, 'show', 'HEAD:docs/convergence/source-manifest.json')).hexdigest()
                == original['original_source_manifest_sha256'], 'Original full source manifest changed')
        require(digest(source / 'Cargo.lock') == original['cargo_lock_sha256'], 'Cargo.lock changed')
        require(m['driver_source_sha256'] == c['shared_runner_sha256']['driver.rs'] and m['profile'] == c['profile'], 'Driver/profile mismatch')
        require('release: 1.100.0' in m['rustc'].splitlines(), 'Wrong compiler identity')
        for key, value in c['compiler_environment'].items():
            require(m['environment'][key] == value, 'Compiler setting changed: ' + key)
        artifacts = [json.loads(line) for line in (path.parent / 'cargo.jsonl').read_text().splitlines()]
        artifacts = [a for a in artifacts if a.get('reason') == 'compiler-artifact']
        require(artifacts == m['artifacts'], 'Cargo raw records differ from manifest')
        for target, expected in [('nazo_state', c['core_features']), ('nazo_state_server', c['server_features']), ('nazo-state-server', c['server_features'])]:
            records = [a for a in artifacts if a['target']['name'] == target]
            require(len(records) == 1, 'Missing or ambiguous artifact: ' + target)
            a = records[0]
            require(sorted(a['features']) == sorted(expected) and not a['fresh'], 'Feature or clean-build contract changed: ' + target)
            require(a['profile']['opt_level'] == '3' and a['profile']['debuginfo'] == 0 and not a['profile']['debug_assertions'], 'Actual profile changed')
        for binary, item in m['binaries'].items():
            require(digest(item['path']) == item['sha256'], 'Actual ELF changed: ' + role + '/' + binary)
        manifests[role] = m; sources[role] = {'manifest': str(path), 'manifest_sha256': digest(path), 'validation_source': str(source),
                                           'source': m['source'], 'binaries': m['binaries']}
    require(len(original_paths) == 1, 'Arms were not built at the same absolute path')
    require(report['builds']['baseline']['cargo_lock_sha256'] == report['builds']['candidate']['cargo_lock_sha256'], 'Causal arms changed dependency lock')
    return manifests, {'main_result_sha256': digest(protocol_output / 'result.json'),
                       'main_harness_manifest_sha256': digest(protocol_output / 'harness-manifest.json'), 'arms': sources,
                       'native_driver_exactly_same_elf': manifests['baseline']['binaries']['native-driver']['sha256'] == manifests['candidate']['binaries']['native-driver']['sha256'],
                       'same_elf_does_not_skip_declared_cells': True}

def summarize(rows, c):
    pairs = {(row['block'], row['role']): row for row in rows}
    require(len(pairs) == len(rows) == c['pairs'] * 2, 'Incomplete or duplicate pair')
    require(set(pairs) == {(i, role) for i in range(c['pairs']) for role in ['control', 'candidate']}, 'Missing declared pair member')
    positive = lambda v: isinstance(v, (int, float)) and math.isfinite(v) and v > 0
    ratios = {metric: [(pairs[i, 'candidate'][metric] / pairs[i, 'control'][metric]
                       if positive(pairs[i, 'candidate'][metric]) and positive(pairs[i, 'control'][metric]) else None)
                      for i in range(c['pairs'])] for metric in FIELDS}
    medians = {metric: statistics.median(values) if all(value is not None for value in values) else None for metric, values in ratios.items()}
    valid = all(row['minimum_samples_met'] and row['time_target_met'] and row['p99_reportable'] for row in rows) and all(positive(medians[m]) for m in c['aa_bounds'])
    failed = [metric for metric, (lower, upper) in c['aa_bounds'].items()
              if not positive(medians[metric]) or not lower <= medians[metric] <= upper]
    adverse = [metric for metric, (lower, upper) in c['aa_bounds'].items()
               if positive(medians[metric]) and (medians[metric] < lower if metric == 'commands_per_second' else medians[metric] > upper)]
    return {'ratios': ratios, 'paired_medians': medians, 'valid': valid, 'aa_passed': valid and not failed,
            'aa_failed_metrics': failed, 'adverse_metrics_if_valid_ab': adverse if valid else [],
            'unknown_metrics': [m for m, v in medians.items() if v is None],
            'absolute_medians': {role: {metric: statistics.median(row[metric] for row in rows if row['role'] == role) for metric in FIELDS}
                                 for role in ['control', 'candidate']}}

def audit_stage(path, shape, phase, c, manifests, module):
    plan = json.loads((path / 'plan.json').read_text()); args = plan['arguments']
    rows = [json.loads(line) for line in (path / 'runs.jsonl').read_text().splitlines()]
    expected_schedule = [[i, role, list(shape)] for i, pair in enumerate(c['pair_order']) for role in pair]
    require(plan['schedule'] == expected_schedule and len(rows) == c['pairs'] * 2, 'Schedule changed')
    require(args['seed'] == c['seed'] and args['blocks'] == c['pairs'] and args['ms'] == c[phase + '_ms'], 'Window changed')
    require(args['min_samples'] == c['minimum_samples'] and args['max_ms'] == c['max_ms'] and args['warmup_batches'] == c['warmup_batches'], 'Sample/time policy changed')
    for role in ['control', 'candidate']:
        expected = manifests['baseline' if role == 'control' or phase == 'aa' else 'candidate']
        require(plan['manifests'][role] == expected, 'Stage source manifest changed')
    reopen_count = 0
    for row, scheduled in zip(rows, expected_schedule):
        require([row['block'], row['role'], [row[k] for k in ['surface', 'mode', 'workload']]] == scheduled, 'Raw invocation order changed')
        m = plan['manifests'][row['role']]; binary = 'native-driver' if shape[0] == 'native' else 'commands-driver'
        require(row['source'] == m['source'] and row['driver_sha256'] == m['binaries'][binary]['sha256'], 'Measured source or binary changed')
        require(row['profile'] == c['profile'] and not row['debug_assertions'], 'Measured profile changed')
        require(row['final_state_verified'] and row['samples'] > 0 and row['effective_mode'] == shape[1], 'Missing semantic oracle')
        require(row['commands'] == row['samples'] * row['batch_commands'] and row['completed_batches'] == row['samples'] + c['warmup_batches'], 'Command or warmup denominator changed')
        require(row['minimum_samples_met'] == (row['samples'] >= c['minimum_samples']) and row['time_target_met'] == (row['seconds'] >= c[phase + '_ms'] / 1000), 'Recorded timing/sample flags differ')
        require(row['p99_reportable'] == (row['samples'] >= 1000 and not row['debug_assertions']), 'P99 reporting flag differs')
        require(row['cpu_total_ns'] == row['process_sample_after']['cpu_ns'] - row['process_sample_before']['cpu_ns'], 'CPU delta differs')
        for metric, expected in [('commands_per_second', row['commands'] / row['seconds']), ('primary_commands_per_second', row['primary_commands'] / row['seconds']),
                                 ('cpu_ns_per_command', row['cpu_total_ns'] / row['commands'])]:
            require(math.isclose(row[metric], expected, rel_tol=1e-12, abs_tol=0), 'Independent metric recomputation differs')
        for metric in ['rss_kib', 'pss_kib']:
            require(row[metric] == row['process_sample_after'][metric], 'Memory attribution differs')
        histogram = Path(row['histogram']); require(histogram.resolve().is_relative_to(path.resolve()), 'Histogram escaped cell')
        require(digest(histogram) == row['histogram_sha256'], 'Histogram changed')
        bins = [tuple(map(int, line.split())) for line in histogram.read_text().splitlines()]
        require(bins == sorted(bins) and all(count > 0 for _, count in bins) and sum(n for _, n in bins) == row['samples'], 'Histogram/sample count differs')
        for percentile in [50, 99]:
            rank = (row['samples'] * percentile + 99) // 100
            for upper, count in bins:
                rank -= count
                if rank <= 0:
                    require(upper / 1000 == row[f'p{percentile}_us'], 'Independent quantile differs'); break
        if shape[1] != 'memory':
            setup, batch = module.bounds(shape[2], c['points'], 'source-v1')
            require(row['wal_bound_profile'] == 'source-v1' and (row['wal_setup_bound'], row['wal_bound_per_batch']) == (setup, batch), 'WAL bound changed')
            require(8 <= row['wal_file_bytes'] <= min(c['wal_mib'] * 1024 * 1024, setup + batch * row['completed_batches']), 'WAL bound violated')
            require(row['reopen'] == {'reopen_verified': True, 'final_checksum': row['final_checksum']}, 'Actual reopened state differs')
            reopen_count += 1
    result = summarize(rows, c); recorded = json.loads((path / 'summary.json').read_text())
    require(len(recorded) == 1 and recorded[0]['ratios'] == result['ratios'] and recorded[0]['paired_medians'] == result['paired_medians'], 'Shared/independent summary differ')
    return {'surface': shape[0], 'mode': shape[1], 'workload': shape[2], 'phase': phase,
            'raw_rows': len(rows), 'reopens': reopen_count, 'raw_sha256': digest(path / 'runs.jsonl'), **result}

@contextlib.contextmanager
def exclusive(path, inherited_fd):
    path = path.resolve(); owned = inherited_fd is None
    if owned:
        path.parent.mkdir(parents=True, exist_ok=True); fd = os.open(path, os.O_CREAT | os.O_RDWR, 0o600)
    else:
        fd = inherited_fd
        require((os.fstat(fd).st_dev, os.fstat(fd).st_ino) == (path.stat().st_dev, path.stat().st_ino), 'Inherited lock FD is not the declared heavy.lock')
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield {'path': str(path), 'inherited_fd': inherited_fd, 'device': os.fstat(fd).st_dev, 'inode': os.fstat(fd).st_ino,
               'physical_host_isolation_inferred': False}
    finally:
        if owned:
            os.close(fd)

def run_stage(argv, cwd, output, timeout):
    """On any interruption, stop this child's entire process group and preserve receipts."""
    output.mkdir(parents=True, exist_ok=False)
    receipt = {'argv': list(map(str, argv)), 'cwd': str(cwd), 'started': now(), 'timeout_seconds': timeout, 'complete': False}
    save(output / 'command.json', receipt); child = None
    try:
        with (output / 'stdout').open('wb') as out, (output / 'stderr').open('wb') as err:
            child = subprocess.Popen(list(map(str, argv)), cwd=cwd, stdout=out, stderr=err, start_new_session=True)
            code = child.wait(timeout=timeout); receipt['returncode'] = code
            require(code == 0, 'Shared runner failed; preserve this first failure and stop')
            receipt['complete'] = True
    finally:
        if child is not None:
            # A failed controller can exit while its driver survives. The owned
            # session must be drained even when the direct child already exited.
            with contextlib.suppress(ProcessLookupError):
                os.killpg(child.pid, signal.SIGTERM)
            if child.poll() is None:
                try:
                    child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
            with contextlib.suppress(ProcessLookupError):
                os.killpg(child.pid, signal.SIGKILL)
        receipt['finished'] = now(); save(output / 'result.json', receipt)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True); parser.add_argument('--shared-run', type=Path, required=True)
    parser.add_argument('--protocol-output', type=Path, required=True); parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--server-cpus', required=True); parser.add_argument('--client-cpus', required=True)
    parser.add_argument('--lock', type=Path, default=Path('/workspace/scratch/pr158-coordination/heavy.lock'))
    parser.add_argument('--lock-fd', type=int); parser.add_argument('--execute', action='store_true')
    a = parser.parse_args(); c = contract(); a.repo = a.repo.resolve(); a.output = a.output.resolve(); a.shared_run = a.shared_run.resolve(); a.protocol_output = a.protocol_output.resolve()
    require(not a.output.exists() and not a.output.is_relative_to(a.repo), 'Use a new output directory outside source')
    a.output.mkdir(parents=True)
    report = {'schema': 'pr158.g.packed-ordinary-controls.v1', 'started': now(), 'complete': False, 'status': 'preparing',
              'contract': c, 'contract_sha256': digest(HERE / 'contract.json'), 'cells': cells(c), 'stages': [], 'no_automatic_adoption': True}
    save(a.output / 'result.json', report)
    previous = signal.getsignal(signal.SIGTERM)
    def interrupted(signum, frame):
        raise InterruptedError('Controller terminated; stop current process group and preserve partial rows')
    signal.signal(signal.SIGTERM, interrupted)
    try:
        module, identity = verify_inputs(a.shared_run, a.repo, c); report['input_identity'] = identity
        server_cpus, client_cpus = module.base.cpu_set(a.server_cpus), module.base.cpu_set(a.client_cpus)
        require(not set(server_cpus) & set(client_cpus) and set(server_cpus + client_cpus) <= os.sched_getaffinity(0), 'CPU sets overlap or are unavailable')
        report['cpu_sets'] = {'measured_process': server_cpus, 'unused_tcp_client_reservation': client_cpus}
        if not a.execute:
            report['status'] = 'plan_only'; report['not_product_or_performance_validation'] = True
            return
        with exclusive(a.lock, a.lock_fd) as lock:
            report['cooperative_exclusive_lock'] = lock
            manifests, original = validate_main(a.protocol_output, c); report['main_artifacts'] = original
            report['input_identity']['no_product_execution'] = False
            report['status'] = 'running'; deadline = time.monotonic() + c['overall_budget_seconds']
            storage = a.output / 'storage'; storage.mkdir()
            for shape in cells(c):
                aa_passed = False
                for phase in ['aa', 'ab']:
                    name = phase + '-' + '-'.join(shape)
                    if phase == 'ab' and not aa_passed:
                        report['stages'].append({'name': name, 'phase': phase, 'shape': shape, 'skipped': True,
                                                 'reason': 'This exact cell failed its completed A/A gate; no A/B attribution'})
                        save(a.output / 'result.json', report); continue
                    remaining = deadline - time.monotonic()
                    require(remaining > 0, 'Declared overall budget exhausted; preserve partial/untested cells')
                    candidate = 'baseline' if phase == 'aa' else 'candidate'
                    cell_path = a.output / 'runs' / name; cell_path.parent.mkdir(exist_ok=True)
                    argv = [sys.executable, a.shared_run, '--role', 'control=' + str(a.protocol_output / 'builds/baseline/manifest.json'),
                            '--role', 'candidate=' + str(a.protocol_output / 'builds' / candidate / 'manifest.json'),
                            '--output', cell_path, '--storage', storage, '--server-cpus', a.server_cpus, '--client-cpus', a.client_cpus,
                            '--surfaces', shape[0], '--modes', shape[1], '--workloads', shape[2], '--blocks', c['pairs'], '--seed', c['seed'],
                            '--ms', c[phase + '_ms'], '--min-samples', c['minimum_samples'], '--max-samples', c['maximum_samples'],
                            '--max-ms', c['max_ms'], '--warmup-batches', c['warmup_batches'], '--max-wal-mib', c['wal_mib'],
                            '--wal-bound-profile', 'source-v1', '--points', c['points'], '--timeout', c['invocation_timeout_seconds']]
                    run_stage(argv, a.output, a.output / 'commands' / name, min(c['stage_timeout_seconds'], remaining))
                    result = audit_stage(cell_path, shape, phase, c, manifests, module)
                    report['stages'].append({'name': name, **result}); aa_passed = result['aa_passed'] if phase == 'aa' else aa_passed
                    save(a.output / 'result.json', report)
                    print(json.dumps({'stage': name, 'valid': result['valid'], 'aa_passed': result['aa_passed'] if phase == 'aa' else None,
                                      'paired_medians': result['paired_medians']}, ensure_ascii=False), flush=True)
            report['complete'] = True
            report['status'] = 'complete_with_inconclusive_cells' if any(s.get('skipped') or s.get('valid') is False for s in report['stages']) else 'complete'
    except BaseException as error:
        report['status'] = 'failed'; report['failure'] = {'type': type(error).__name__, 'message': str(error)}
        (a.output / 'failure.txt').write_text(traceback.format_exc()); raise
    finally:
        report['finished'] = now(); save(a.output / 'result.json', report); signal.signal(signal.SIGTERM, previous)

if __name__ == '__main__':
    main()
