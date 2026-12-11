"""Finite paired Session G performance cells; preserve every result and histogram."""
import argparse
import contextlib
import fcntl
import hashlib
import importlib.util
import itertools
import json
import math
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
HELPER = HERE.parent / 'pr158_performance' / 'run.py'
spec = importlib.util.spec_from_file_location('pr158_existing_runner', HELPER)
base = importlib.util.module_from_spec(spec)
spec.loader.exec_module(base)
WORKLOADS = [f'ts-{kind}-{data}' for kind in ('range', 'upsert', 'append', 'twa')
             for data in ('regular', 'irregular')] + [
    'ts-twa-trailing-nan', 'topk-collision-high', 'topk-collision-small',
    'topk-matched', 'topk-decay-one', 'kv-get', 'kv-set',
    'hll-cached-dense', 'hll-cached-sparse', 'hll-refresh',
    'hll-pfadd-existing', 'hll-missing']


def verify_binary(manifest, name):
    binary = manifest['binaries'][name]
    path = Path(binary['path'])
    if base.digest(path) != binary['sha256']:
        raise ValueError(f'{name} ELF SHA256 no longer matches its build manifest')
    return path


def bounds(workload, points, profile='legacy'):
    """Conservative logical-WAL bound, common to both source arms."""
    if profile == 'source-v1':
        # These bounds follow the frozen driver's fixed keys/values and the
        # ordinary postcard Mutation/WAL layouts, not observed file lengths.
        # The original experiment's conservative caps remain the default.
        if workload == 'kv-set':
            return 1024 * 1024, 256
        if workload == 'hll-refresh':
            return 1024 * 1024, 256
        if workload in ('topk-collision-high', 'topk-decay-one'):
            return 1024 * 1024, 512
        if workload in ('ts-upsert-regular', 'ts-upsert-irregular') and points == 32:
            return 1024 * 1024, 32 * 1024
    if workload.startswith('hll-'):
        elements = {'hll-cached-dense': 4096, 'hll-pfadd-existing': 4096,
                    'hll-cached-sparse': 128, 'hll-refresh': 1,
                    'hll-missing': 0}[workload]
        return ((elements + 13) // 14 + 6) * 20_000, 60_000 if workload == 'hll-refresh' else 0
    if workload.startswith('kv-'):
        return 8192, 8192 if workload == 'kv-set' else 0
    if workload.startswith('ts-'):
        setup = points * 8192 + 16 * points * (points + 1)
        if '-append-' in workload:
            return setup + 8192, setup + 8192
        if '-upsert-' in workload:
            return setup, 2 * min(8, points) * (8192 + 32 * points)
        return setup, 0
    width = 256 if workload == 'topk-matched' else 1
    frame = 4096 + width * 4 * 8
    return 3 * frame, frame * (2 if workload == 'topk-decay-one' else 1)


def one(a, role, manifest, case, block, ordinal, shared_wire):
    surface, mode, workload = case
    tcp = surface == 'tcp'
    binary = shared_wire if tcp else verify_binary(
        manifest, 'native-driver' if surface == 'native' else 'commands-driver')
    server_binary = verify_binary(manifest, 'server') if tcp else None
    points = a.points or (128 if workload.startswith('ts-append-') else 1024)
    setup_bound, batch_bound = bounds(workload, points, a.wal_bound_profile)
    budget = a.max_wal_mib * 1024 * 1024
    cap = a.max_samples
    if mode != 'memory':
        if shutil.disk_usage(a.storage).free < budget + 64 * 1024 * 1024:
            raise RuntimeError('insufficient free space for the declared WAL budget')
        remaining = budget - setup_bound - a.warmup_batches * batch_bound
        if remaining <= 0:
            raise ValueError('WAL budget cannot cover setup and warmup')
        if batch_bound:
            cap = min(cap, max(1, remaining // batch_bound))
    cell_name = f'{ordinal:04d}-{block}-{role}-{surface}-{mode}-{workload}'
    receipt = a.output / cell_name
    receipt.mkdir()
    histogram = receipt / 'histogram.txt'
    env = dict(os.environ, POINTS=str(points), MIN_SAMPLES=str(a.min_samples),
               MAX_SAMPLES=str(cap), MAX_MS=str(a.max_ms),
               WARMUP_BATCHES=str(a.warmup_batches), HISTOGRAM=str(histogram), INCREMENT=str(a.increment))
    command = None
    with tempfile.TemporaryDirectory(prefix='session-g-', dir=a.storage) as temporary:
        directory = Path(temporary)
        context = (base.server(server_binary, mode, a.server_cpus, directory, 1)
                   if tcp else contextlib.nullcontext((None, None, mode)))
        try:
            with context as (port, server_pid, effective_mode):
                command = [str(binary), 'tcp' if tcp else mode,
                           str(port) if tcp else str(directory), workload, str(a.ms)]
                cores = a.client_cpus if tcp else a.server_cpus
                with (receipt / 'driver.log').open('w') as stderr:
                    child = subprocess.Popen(command, env=env, stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, stderr=stderr, text=True, bufsize=1,
                        preexec_fn=lambda: os.sched_setaffinity(0, cores))
                    try:
                        if base.read_result(child, a.timeout) != {'phase': 'ready'}:
                            raise ValueError('unexpected ready barrier')
                        before = base.sample(server_pid or child.pid)
                        child.stdin.write('run\n'); child.stdin.flush()
                        if base.read_result(child, a.timeout) != {'phase': 'measured'}:
                            raise ValueError('unexpected measured barrier')
                        after = base.sample(server_pid or child.pid)
                        child.stdin.write('finish\n'); child.stdin.flush()
                        row = base.read_result(child, a.timeout)
                        if child.wait(timeout=a.timeout) != 0:
                            raise RuntimeError('driver failed after its measured barrier')
                        if not row['final_state_verified'] or row['samples'] == 0:
                            raise ValueError('missing final-state or sample oracle')
                        if row['debug_assertions'] and not a.allow_debug:
                            raise ValueError('debug driver is diagnostic-only; pass --allow-debug explicitly')
                    finally:
                        if child.poll() is None:
                            child.kill()
                        child.wait()
                        child.stdin.close(); child.stdout.close()
            cpu_ns = after['cpu_ns'] - before['cpu_ns']
            if (directory / 'server.log').exists():
                shutil.copy2(directory / 'server.log', receipt / 'server-initial.log')
            observed_histogram = [tuple(map(int, line.split())) for line in histogram.read_text().splitlines()]
            if sum(n for _, n in observed_histogram) != row['samples']:
                raise ValueError('histogram/sample-count mismatch')
            reopen = None
            wal = directory / 'state.wal'
            wal_bytes = wal.stat().st_size if wal.exists() else None
            if mode != 'memory':
                if not wal.exists():
                    raise ValueError('ordinary native WAL is absent')
                with wal.open('rb') as stream:
                    if stream.read(8) != b'NZSTATE1':
                        raise ValueError('unexpected WAL format for the declared byte bound')
                if wal_bytes > budget or wal_bytes > setup_bound + row['completed_batches'] * batch_bound:
                    raise ValueError('actual WAL exceeds the declared source/setup/batch bound')
                reopen_context = (base.server(server_binary, mode, a.server_cpus, directory, 1)
                    if tcp else contextlib.nullcontext((None, None, mode)))
                with reopen_context as (port, _, _):
                    reopen_command = [str(binary), 'tcp' if tcp else mode,
                        str(port) if tcp else str(directory), workload, '1', str(row['completed_batches'])]
                    with (receipt / 'reopen.log').open('w') as stderr:
                        output = subprocess.check_output(reopen_command, env=env, stderr=stderr,
                            text=True, timeout=a.timeout,
                            preexec_fn=lambda: os.sched_setaffinity(0, cores))
                    reopen = json.loads(output)
                    if reopen != {'reopen_verified': True, 'final_checksum': row['final_checksum']}:
                        raise ValueError('reopened state differs from the acknowledged final state')
            if (directory / 'server.log').exists():
                shutil.copy2(directory / 'server.log', receipt / ('server-reopen.log' if reopen else 'server.log'))
            result = dict(block=block, role=role, surface=surface, mode=mode,
                effective_mode=effective_mode, command=command,
                driver_sha256=base.digest(binary), source=manifest.get('source'),
                profile=manifest.get('profile'),
                declared_native_features=manifest.get('native_feature_contract', manifest.get('feature_contract')),
                **row, cpu_total_ns=cpu_ns, cpu_ns_per_command=cpu_ns / row['commands'],
                cpu_ns_per_primary_command=cpu_ns / row['primary_commands'],
                rss_kib=after['rss_kib'], pss_kib=after['pss_kib'], peak_rss_kib=after['peak_rss_kib'],
                process_sample_before=before, process_sample_after=after,
                maximum_samples=cap, wal_bound_per_batch=batch_bound,
                wal_setup_bound=setup_bound, wal_file_bytes=wal_bytes,
                wal_bound_profile=a.wal_bound_profile,
                reopen=reopen,
                p99_reportable=row['samples'] >= 1000 and not row['debug_assertions'],
                histogram=str(histogram), histogram_sha256=base.digest(histogram))
            (receipt / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
            return result
        except BaseException as error:
            failure = dict(role=role, block=block, surface=surface, mode=mode,
                workload=workload, command=command, error_type=type(error).__name__, error=str(error))
            (receipt / 'failure.json').write_text(json.dumps(failure, indent=2) + '\n')
            # Keep failing database state, original logs and output rather than relabeling a retry.
            shutil.copytree(directory, receipt / 'failed-state', dirs_exist_ok=True)
            raise


def summarize(rows, roles):
    comparisons = []
    control = roles[0]
    metrics = ['commands_per_second', 'primary_commands_per_second', 'p99_us',
               'cpu_ns_per_command', 'rss_kib', 'pss_kib']
    cells = sorted({(r['surface'], r['mode'], r['workload']) for r in rows})
    for candidate in roles[1:]:
        for cell in cells:
            selected = [r for r in rows if (r['surface'], r['mode'], r['workload']) == cell]
            parents = {r['block']: r for r in selected if r['role'] == control}
            candidates = {r['block']: r for r in selected if r['role'] == candidate}
            # Preserve every observed block, including an incomplete pair. A
            # zero process-clock delta in a short smoke is an unknown CPU ratio,
            # not a division error, zero cost, or permission to discard a pair.
            blocks = sorted(parents.keys() | candidates.keys())
            ratios, unavailable = {}, {}
            for metric in metrics:
                values, errors = [], []
                for block in blocks:
                    reason, ratio = None, None
                    if block not in parents or block not in candidates:
                        reason = 'missing_pair_member'
                    else:
                        denominator, numerator = parents[block][metric], candidates[block][metric]
                        if denominator is None or not math.isfinite(denominator) or denominator <= 0:
                            reason = 'zero_negative_or_nonfinite_control'
                        elif numerator is None or not math.isfinite(numerator) or numerator <= 0:
                            reason = 'zero_negative_or_nonfinite_candidate'
                        else:
                            ratio = numerator / denominator
                            if not math.isfinite(ratio):
                                reason, ratio = 'nonfinite_ratio', None
                    values.append(ratio)
                    if reason:
                        errors.append(dict(block=block, reason=reason))
                ratios[metric], unavailable[metric] = values, errors
            medians = {metric: statistics.median(values) if values and all(v is not None for v in values) else None
                       for metric, values in ratios.items()}
            complete_pairs = bool(blocks) and parents.keys() == candidates.keys()
            comparisons.append(dict(control=control, candidate=candidate,
                surface=cell[0], mode=cell[1], workload=cell[2], blocks=blocks,
                ratios=ratios, paired_medians=medians, unavailable_ratios=unavailable,
                metric_attribution={metric: 'known' if value is not None else 'unknown' for metric, value in medians.items()},
                unknown_ratio_policy='Keep every pair; any unknown pair makes that entire metric median unknown.',
                all_pairs_complete=complete_pairs,
                all_sample_and_time_gates_met=complete_pairs and all(r['minimum_samples_met'] and r['time_target_met']
                    for r in selected if r['role'] in (control, candidate)),
                all_p99_reportable=complete_pairs and all(r['p99_reportable'] for r in selected
                    if r['role'] in (control, candidate))))
    return comparisons


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--role', action='append', required=True, metavar='NAME=MANIFEST')
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--storage', required=True, type=Path)
    p.add_argument('--server-cpus', required=True, type=base.cpu_set)
    p.add_argument('--client-cpus', required=True, type=base.cpu_set)
    p.add_argument('--surfaces', nargs='+', choices=['native', 'commands', 'tcp'], default=['native', 'commands', 'tcp'])
    p.add_argument('--modes', nargs='+', choices=['memory', 'write', 'sync'], default=['memory'])
    p.add_argument('--workloads', nargs='+', choices=WORKLOADS, required=True)
    p.add_argument('--blocks', type=int, default=3)
    p.add_argument('--ms', type=int, default=1500)
    p.add_argument('--min-samples', type=int, default=1000)
    p.add_argument('--max-samples', type=int, default=1_000_000)
    p.add_argument('--max-ms', type=int, default=60_000)
    p.add_argument('--warmup-batches', type=int, default=4)
    p.add_argument('--max-wal-mib', type=int, default=512)
    p.add_argument('--wal-bound-profile', choices=['legacy', 'source-v1'], default='legacy',
                   help='explicit frozen-driver/source proof; preserve legacy caps in the original cohort')
    p.add_argument('--points', type=int)
    p.add_argument('--increment', type=int, default=1024)
    p.add_argument('--timeout', type=int, default=180)
    p.add_argument('--seed', type=int, default=15807)
    p.add_argument('--lock', type=Path, help='agreed cooperative lock, not proof of physical host exclusivity')
    p.add_argument('--allow-debug', action='store_true', help='retain diagnostic rows with non-reportable P99')
    a = p.parse_args()
    if set(a.server_cpus) & set(a.client_cpus):
        p.error('client and server CPU sets must be disjoint')
    if min(a.blocks, a.ms, a.min_samples, a.max_samples, a.max_ms, a.max_wal_mib) <= 0:
        p.error('counts and durations must be positive')
    if not 1 <= a.increment <= 100_000:
        p.error('--increment must be 1..=100000')
    a.output = a.output.resolve(); a.output.mkdir(parents=True, exist_ok=False)
    a.storage = a.storage.resolve(); a.storage.mkdir(parents=True, exist_ok=True)
    manifests = {}
    for role in a.role:
        name, file = role.split('=', 1)
        if not name.replace('-', '').replace('_', '').isalnum() or name in manifests:
            p.error('role names must be distinct simple identifiers')
        manifest = json.loads(Path(file).read_text())
        if not manifest.get('complete'):
            p.error('incomplete build manifest')
        if manifest.get('driver_source_sha256') != base.digest(HERE / 'driver.rs'):
            p.error('driver source hash differs; relink the same driver for every arm')
        manifests[name] = manifest
    roles = list(manifests)
    if len({m.get('profile') for m in manifests.values()}) != 1:
        p.error('all compared build profiles must match')
    actual_features = {}
    for role, manifest in manifests.items():
        artifacts = manifest.get('artifacts', [])
        if isinstance(artifacts, dict):
            artifacts = [item for group in artifacts.values() for item in group]
        required = ['nazo_state'] + (['nazo_state_server'] if any(s != 'native' for s in a.surfaces) else [])
        actual_features[role] = {}
        for target in required:
            sets = {tuple(sorted(item.get('features', []))) for item in artifacts
                    if item.get('target', {}).get('name') == target}
            if len(sets) != 1:
                p.error(f'{role}: expected exactly one recorded feature set for {target}, got {sets}')
            actual_features[role][target] = list(next(iter(sets)))
        if not {'timeseries', 'probabilistic', 'json', 'search', 'key-watch', 'persistence'} <= set(actual_features[role]['nazo_state']):
            p.error(f'{role}: Native must use the full production core feature union')
    if any(value != actual_features[roles[0]] for value in actual_features.values()):
        p.error('actual per-artifact feature sets differ across roles')
    rng = random.Random(a.seed)
    schedule = []
    for block in range(a.blocks):
        cases = list(itertools.product(a.surfaces, a.modes, a.workloads))
        rng.shuffle(cases)
        for case in cases:
            order = roles.copy(); rng.shuffle(order)
            schedule.extend((block, role, case) for role in order)
    # The TCP client is the exact same executable across all service roles.
    shared_wire = verify_binary(manifests[roles[0]], 'wire-driver') if 'tcp' in a.surfaces else None
    metadata = dict(arguments={k: str(v) if isinstance(v, Path) else v for k, v in vars(a).items()},
        schedule=schedule, manifests=manifests, actual_features=actual_features, helper_sha256=base.digest(HELPER),
        driver_sha256=base.digest(HERE / 'driver.rs'), runner_sha256=base.digest(Path(__file__)),
        uname=list(os.uname()), allowed_cpus=sorted(os.sched_getaffinity(0)),
        started_at_utc=time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
        resource_exclusivity='coordinated externally; physical host isolation not inferred')
    (a.output / 'plan.json').write_text(json.dumps(metadata, indent=2) + '\n')
    lock = a.lock.open('a') if a.lock else None
    if lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    rows = []
    try:
        with (a.output / 'runs.jsonl').open('w') as output:
            for ordinal, (block, role, case) in enumerate(schedule):
                result = one(a, role, manifests[role], case, block, ordinal, shared_wire)
                rows.append(result)
                output.write(json.dumps(result) + '\n'); output.flush()
                print(json.dumps({k: result[k] for k in ('block', 'role', 'surface', 'mode', 'workload', 'commands_per_second', 'p99_us', 'cpu_ns_per_command', 'minimum_samples_met', 'time_target_met')}), flush=True)
        (a.output / 'summary.json').write_text(json.dumps(summarize(rows, roles), indent=2) + '\n')
    finally:
        if lock:
            lock.close()


if __name__ == '__main__':
    main()
