#!/usr/bin/env python3
"""Read-only independent audit of S's completed 24-process tail-v2 plan.

Never executes an engine, builds code, changes S evidence or pools populations.
Run under the shared timing lock after execution.json reports completion.
The recorded build paths are verified when available; unavailable local files
are explicitly retained in the audit rather than represented as verified.
"""
import argparse
import csv
import datetime
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import subprocess

PIN = 'af3f425c13d345e168eddb91dec60ee53baee237'
ROLES = ('read', 'write', 'transaction')
ORDER = [('mixed_tx', 4, 100000), ('changing_write', 1, 100000),
         ('mixed50', 1, 200000), ('changing_write', 4, 25000),
         ('mixed50', 4, 50000), ('mixed_tx', 1, 400000)]


def sha(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


def close(a, b):
    assert math.isclose(a, b, rel_tol=1e-10, abs_tol=1e-8), (a, b)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', type=Path, default=Path('/workspace/scratch/3dd28f6bb068/nazo-state/research/persistence-sync-concurrency'))
    parser.add_argument('--output', type=Path, default=Path(__file__).parent / 'tail-final')
    args = parser.parse_args()
    base = args.base.resolve()
    folder = base / 'evidence/qualified-tail-steady-v2'
    inventory = {}

    def load(path):
        data = path.read_bytes()
        inventory[str(path.relative_to(base))] = {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data)}
        return json.loads(data)

    execution = load(folder / 'execution.json')
    assert execution['complete'] is True, 'Wait for the complete registered plan.'
    if 'returncode' in execution:
        assert execution['returncode'] == 0
    plan = load(folder / 'tail-plan.json')
    assert execution['plan_sha256'] == sha(folder / 'tail-plan.json')
    assert plan['minimum_samples'] == 100000 and plan['no_pooling_across_processes']
    assert plan['stop_mode'] == 'keep-callers' and len(plan['groups']) == 6
    assert sha(base / 'bench/run.py') == plan['runner_sha256']
    assert sha(base / 'bench/tail_plan.py') == plan['generator_sha256']
    for rel in ('bench/run.py', 'bench/tail_plan.py'):
        current = base / rel
        inventory[rel] = {'sha256': sha(current), 'bytes': current.stat().st_size}
    builds, availability = {}, []
    for variant in ('baseline', 'candidate'):
        path = base / f'evidence/tail-v2-build-{variant}.json'
        build = load(path)
        identity = plan['build_identities'][variant]
        assert sha(path) == identity['build_receipt_sha256']
        assert build['binary_sha256'] == identity['binary_sha256']
        assert build['source_files'] == identity['source_files']
        assert build['git_head'] == PIN and build['source_unchanged_during_build']
        assert build['rustc'].startswith('rustc 1.100.0 (0ef1bc386')
        assert all(flag in build['argv'] for flag in ('--release', '--locked', '--offline'))
        assert all(v is None for v in build['build_environment'].values())
        for rel, expected in build['source_files'].items():
            source = Path(build['source']) / rel
            present = source.is_file()
            if present:
                assert sha(source) == expected, source
            availability.append({'variant': variant, 'path': str(source), 'kind': 'source', 'available_and_verified': present, 'sha256': expected})
            if variant == 'baseline' and not rel.startswith('research/'):
                git_data = subprocess.check_output(['git', '-C', str(base.parents[1]), 'show', PIN + ':' + rel])
                assert hashlib.sha256(git_data).hexdigest() == expected
        binary = Path(build['binary'])
        if binary.is_file():
            assert sha(binary) == build['binary_sha256']
        availability.append({'variant': variant, 'path': str(binary), 'kind': 'executed_elf', 'available_and_verified': binary.is_file(), 'sha256': build['binary_sha256']})
        builds[variant] = build
    assert builds['baseline']['rustc'] == builds['candidate']['rustc']
    for rel in ('research/persistence-sync-concurrency/bench/main.rs', 'research/persistence-sync-concurrency/bench/Cargo.toml', 'research/persistence-sync-concurrency/bench/Cargo.lock'):
        assert builds['baseline']['source_files'][rel] == builds['candidate']['source_files'][rel]

    verified_rows, verified_pairs, intervals = [], [], []
    active_population_sizes, null_populations, metric_checks, sample_count = [], 0, 0, 0
    for index, group in enumerate(plan['groups']):
        work, threads, quota = ORDER[index]
        assert (group['group'], group['work'], group['threads'], group['operations_per_thread']) == (index, work, threads, quota)
        assert group['payloads'] == '64,4096' and group['stop_mode'] == 'keep-callers'
        expected_variants = ['baseline', 'candidate'] if index % 2 == 0 else ['candidate', 'baseline']
        assert group['variants'].split(',') == expected_variants
        registered_period = {'changing_write': [1], 'mixed50': [0, 1], 'mixed_tx': [1, 2, 0, 0]}[work]
        minimum_roles = {role: threads * quota * registered_period.count(position) // len(registered_period)
                         for position, role in enumerate(ROLES) if registered_period.count(position)}
        assert group['minimum_role_samples_per_process'] == minimum_roles
        group_folder = folder / f'{index:02d}-{work}-t{threads}'
        environment = load(group_folder / 'environment.json')
        assert environment['runner_sha256'] == plan['runner_sha256'] == sha(group_folder / 'run-source.py')
        run_snapshot = group_folder / 'run-source.py'
        inventory[str(run_snapshot.relative_to(base))] = {'sha256': sha(run_snapshot), 'bytes': run_snapshot.stat().st_size}
        arguments = environment['arguments']
        for key, value in dict(variants=group['variants'], works=work, threads=str(threads),
                               payloads='64,4096', passes='latency', repetitions=1, operations=quota,
                               stop_mode='keep-callers', keys=1024, shards=256, seed=490164 + index,
                               cpus='0,1,2,3', timeout=1800, lock='/tmp/nazo-state-round5-timing.lock').items():
            assert arguments[key] == value, (index, key)
        group_builds = load(group_folder / 'builds.json')
        for variant in ('baseline', 'candidate'):
            assert group_builds[variant] == builds[variant]
        specs = load(group_folder / 'plan.json')
        blocks = [dict(rep=0, work=work, threads=threads, payload=payload, **{'pass': 'latency'}, seed=490164 + index) for payload in (64, 4096)]
        random.Random(490164 + index).shuffle(blocks)
        expected_specs = [dict(block, block=block_number, within_block=position, variant=variant)
                          for block_number, block in enumerate(blocks) for position, variant in enumerate(expected_variants)]
        assert specs == expected_specs
        rows_path = group_folder / 'rows.jsonl'
        raw_rows = rows_path.read_bytes()
        inventory[str(rows_path.relative_to(base))] = {'sha256': hashlib.sha256(raw_rows).hexdigest(), 'bytes': len(raw_rows)}
        rows = [json.loads(line) for line in raw_rows.decode().splitlines()]
        assert len(rows) == 4 and len({row['id'] for row in rows}) == 4
        by_payload = {}
        for serial, (spec, row) in enumerate(zip(specs, rows)):
            ident = f'{serial:04d}-r0-{spec["variant"]}-{work}-t{threads}-s{spec["payload"]}-latency'
            assert row['id'] == ident and all(row[k] == v for k, v in spec.items())
            receipt = load(group_folder / (ident + '.json'))
            assert receipt['id'] == ident and receipt['spec'] == spec and receipt['returncode'] == 0
            assert receipt['binary_sha256'] == builds[spec['variant']]['binary_sha256']
            assert receipt['argv'][0] == builds[spec['variant']]['binary']
            output = json.loads(receipt['stdout'])
            assert dict(id=ident, **spec, **output) == row
            assert len(receipt['argv'][1:]) % 2 == 0
            flags = dict(zip(receipt['argv'][1::2], receipt['argv'][2::2]))
            expected_flags = {'--engine': 'nazo', '--threads': str(threads), '--payload': str(spec['payload']),
                              '--work': work, '--pass': 'latency', '--operations': str(quota), '--keys': '1024',
                              '--stop-mode': 'keep-callers', '--seed': str(490164 + index), '--shards': '256', '--cpus': '0,1,2,3'}
            assert all(flags[k] == v for k, v in expected_flags.items())
            config = output['config']
            assert config['threads'] == threads and config['payload'] == spec['payload'] and config['work'] == work
            assert config['keys'] == 1024 and config['shards'] == 256 and config['pass'] == 'latency'
            assert config['operations_per_thread'] == quota and config['stop_mode'] == 'keep-callers'
            assert config['fault_kind'] == 'none' and config['cpus'] == [0, 1, 2, 3]
            assert config['seed'] == spec['seed'] and config['directory'] == flags['--directory']
            assert output['data_valid'] and output['oracle']['clean_reopen'] and output['oracle']['exact_version_counters']
            assert output['oracle']['live_full_payload_keys'] == output['oracle']['recovered_full_payload_keys'] == 1024
            assert output['oracle']['sigkill'] is False
            assert not Path(config['directory']).exists(), 'Successful run data unexpectedly still present.'
            stop = output['stop']
            assert stop['mode'] == 'keep-callers' and not stop['aborted'] and stop['thresholds_reached'] == threads
            assert stop['minimum_operations_per_worker'] == quota
            workers = output['workers']
            assert [worker['worker_id'] for worker in workers] == list(range(threads))
            assert sorted(worker['threshold_ordinal'] for worker in workers) == list(range(1, threads + 1))
            expected_roles = [0, 0, 0]
            period = {'changing_write': [1], 'mixed50': [0, 1], 'mixed_tx': [1, 2, 0, 0]}[work]
            for worker in workers:
                actual = worker['actual_operations']
                assert actual >= quota and actual == sum(worker['roles']) and worker['error'] is None
                full, remainder = divmod(actual, len(period))
                expected = [full * period.count(role) + sum(period[(position + worker['worker_id']) % len(period)] == role for position in range(remainder)) for role in range(3)]
                assert worker['roles'] == expected
                expected_roles = [a + b for a, b in zip(expected_roles, expected)]
                assert 0 <= worker['start_ns'] <= worker['threshold_ns'] <= stop['common_stop_ns'] <= worker['stop_observed_ns'] <= worker['end_ns'] <= output['cpu_window_wall_ns']
            assert stop['first_threshold_ns'] == min(worker['threshold_ns'] for worker in workers)
            assert stop['last_threshold_ns'] == max(worker['threshold_ns'] for worker in workers)
            assert output['operations'] == sum(expected_roles)
            assert output['logical_mutations'] == output['oracle']['logical_mutation_count'] == expected_roles[1] + 2 * expected_roles[2]
            assert output['worker_cpu_ns'] == sum(worker['thread_cpu_ns'] for worker in workers) <= output['process_cpu_ns']
            assert output['first_worker_end_ns'] == min(worker['end_ns'] for worker in workers)
            assert output['last_worker_end_ns'] == max(worker['end_ns'] for worker in workers) == output['worker_service_wall_ns']
            assert output['drain_tail_ns'] == output['last_worker_end_ns'] - output['first_worker_end_ns']
            assert stop['common_stop_drain_ns'] == output['last_worker_end_ns'] - stop['common_stop_ns']
            assert output['service_end_to_cpu_end_ns'] == output['cpu_window_wall_ns'] - output['last_worker_end_ns']
            close(output['drain_tail_fraction'], output['drain_tail_ns'] / output['last_worker_end_ns'])
            close(stop['common_stop_drain_fraction'], stop['common_stop_drain_ns'] / output['last_worker_end_ns'])
            close(output['cpu_ns_op'], output['process_cpu_ns'] / output['operations'])
            close(output['worker_cpu_ns_op'], output['worker_cpu_ns'] / output['operations'])
            close(output['ops_s'], output['operations'] * 1e9 / output['worker_service_wall_ns'])
            close(output['mean_cpu_cores'], output['process_cpu_ns'] / output['cpu_window_wall_ns'])
            populations = {}
            for role_index, role in enumerate(ROLES):
                data = output['roles'][role]
                assert data['operations'] == expected_roles[role_index]
                populations[role] = {}
                for boundary in ('request', 'api'):
                    hist = data[boundary]
                    size, bins = hist['samples'], hist['buckets']
                    assert size == data['operations'] == sum(count for _, count in bins)
                    assert hist['hdr_significant_digits'] == 3 and hist['p999_min_samples'] == 100000
                    assert all(count > 0 for _, count in bins) and all(a[0] < b[0] for a, b in zip(bins, bins[1:]))
                    if size:
                        assert size >= 100000, 'An active population lacks single-process P99.9 qualification.'
                        active_population_sizes.append(size)
                    else:
                        null_populations += 1
                    for label, numerator in (('p95_ns', 95), ('p99_ns', 99), ('p999_ns', 999)):
                        if not size:
                            assert hist[label] is None
                            continue
                        denominator = 1000 if numerator == 999 else 100
                        rank = (size * numerator + denominator - 1) // denominator
                        cumulative = 0
                        for value, count in bins:
                            cumulative += count
                            if cumulative >= rank:
                                assert hist[label] == value, (ident, role, boundary, label)
                                break
                    assert hist['max_ns'] == (bins[-1][0] if bins else None)
                    populations[role][boundary] = {key: hist[key] for key in ('samples', 'p95_ns', 'p99_ns', 'p999_ns')}
            bounds = output['memory_samples_bounds_ns']
            samples = output['memory_samples']
            assert len(bounds) == len(samples) == output['memory_sample_count'] >= 2
            assert all(0 <= start <= end <= output['cpu_window_wall_ns'] for start, end in bounds)
            assert all(a[1] <= b[0] for a, b in zip(bounds, bounds[1:]))
            assert output['memory_first_sample_ns'] == bounds[0][0] and output['memory_last_sample_ns'] == bounds[-1][1]
            assert bounds[-1][0] >= output['last_worker_end_ns']
            assert output['memory_max_interval_ns'] == max(b[0] - a[0] for a, b in zip(bounds, bounds[1:]))
            assert all([sample['start_ns'], sample['end_ns']] == bound for sample, bound in zip(samples, bounds))
            for key in ('rss_kib', 'pss_kib'):
                values = [sample[key] for sample in samples if sample[key] is not None]
                assert output['sampled_peak'][key] == (max(values) if values else None)
                assert output['memory_after'][key] == samples[-1][key]
            sample_count += len(samples)
            assert receipt['start_utc_ns'] <= receipt['end_utc_ns']
            assert receipt['end_utc_ns'] - receipt['start_utc_ns'] >= output['cpu_window_wall_ns']
            intervals.append((receipt['start_utc_ns'], receipt['end_utc_ns'], str(index) + '/' + ident))
            summary = dict(group=index, id=ident, variant=spec['variant'], work=work, threads=threads, payload=spec['payload'],
                           independent_repeat=0, operations=output['operations'], ops_s=output['ops_s'], cpu_ns_op=output['cpu_ns_op'],
                           cpu_window_wall_ns=output['cpu_window_wall_ns'], worker_service_wall_ns=output['worker_service_wall_ns'],
                           common_stop_drain_fraction=stop['common_stop_drain_fraction'], original_exit_drain_fraction=output['drain_tail_fraction'],
                           memory_samples=len(samples), memory_max_interval_ns=output['memory_max_interval_ns'], sampled_peak=output['sampled_peak'], roles=populations,
                           complete_oracle=True, all_active_populations_qualified=True)
            verified_rows.append(summary)
            by_payload[spec['payload'], spec['variant']] = output

        pairs = load(group_folder / 'pairs.json')
        assert len(pairs) == 2 and {pair['payload'] for pair in pairs} == {64, 4096}
        for pair in pairs:
            assert pair['work'] == work and pair['threads'] == threads and pair['pass'] == 'latency' and pair['ratio'] == 'candidate/baseline'
            baseline, candidate = (by_payload[pair['payload'], variant] for variant in ('baseline', 'candidate'))
            metrics = {}
            for name, claim in pair['metrics'].items():
                def get(row):
                    if name in ('ops_s', 'cpu_ns_op', 'worker_cpu_ns_op'):
                        return row[name]
                    if name.startswith('sampled_peak.'):
                        return row['sampled_peak'][name.split('.')[1]]
                    role, boundary, quantile = name.split('.')
                    return row['roles'][role][boundary][quantile]
                b, c = get(baseline), get(candidate)
                values = [c / b] if b is not None and c is not None and b != 0 else []
                assert len(claim['per_rep']) == len(values)
                if values:
                    close(claim['per_rep'][0], values[0])
                    for key in ('median', 'min', 'max'):
                        close(claim[key], values[0])
                else:
                    assert all(claim[key] is None for key in ('median', 'min', 'max'))
                if 'valid_repetitions' in claim:
                    assert claim['valid_repetitions'] == len(values)
                metrics[name] = values[0] if values else None
                metric_checks += 1
            assert len(metrics) == 23
            verified_pairs.append(dict(work=work, threads=threads, payload=pair['payload'], independent_repeats=1, metrics=metrics))

    assert len(verified_rows) == 24 and len(verified_pairs) == 12 and metric_checks == 276
    assert len(active_population_sizes) == 96 and null_populations == 48
    assert all(right[0] >= left[1] for left, right in zip(intervals, intervals[1:])), 'Observed process intervals overlap.'
    # Check all read inputs again before writing any final audit artifact.
    assert all(sha(base / name) == meta['sha256'] for name, meta in inventory.items())
    assert all(not entry['available_and_verified'] or sha(entry['path']) == entry['sha256'] for entry in availability)
    result = {'checked_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(), 'fixed_baseline': PIN,
              'complete_processes': 24, 'planned_processes': 24, 'independent_repeats_per_cell': 1,
              'qualified_active_populations': len(active_population_sizes), 'inactive_null_populations': null_populations,
              'samples_min': min(active_population_sizes), 'samples_max': max(active_population_sizes),
              'paired_cells': 12, 'paired_metrics_recomputed': metric_checks, 'memory_samples_verified': sample_count,
              'execution_complete': True, 'source_or_elf_availability': availability,
              'all_local_source_and_elf_paths_available_and_verified': all(row['available_and_verified'] for row in availability),
              'inputs_unchanged_during_audit': True, 'inputs': inventory, 'rows': verified_rows, 'pairs': verified_pairs,
              'limitations': ['single repetition, not repeatable tail improvement', 'request-weighted keep-callers population',
                              'separate latency harness/pass, not comparable to v1 fixed-work or uninstrumented throughput',
                              'clean-reopen oracle is not a new SIGKILL or physical-power-loss experiment',
                              'guest hardware and physical exclusivity unknown'],
              'auditor_sha256': sha(__file__)}
    args.output.mkdir(parents=True, exist_ok=True)
    path = args.output / 'TAIL_FINAL_AUDIT.json'
    assert not path.exists(), 'Use a fresh audit output directory; do not overwrite.'
    path.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
    flat = []
    for pair in verified_pairs:
        flat.append({**{key: pair[key] for key in ('work', 'threads', 'payload', 'independent_repeats')}, **pair['metrics']})
    with (args.output / 'TAIL_FINAL_PAIRS.csv').open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=list(flat[0]))
        writer.writeheader()
        writer.writerows(flat)
    print(json.dumps({key: result[key] for key in ('checked_utc', 'complete_processes', 'qualified_active_populations',
                                                  'samples_min', 'samples_max', 'paired_metrics_recomputed',
                                                  'memory_samples_verified', 'all_local_source_and_elf_paths_available_and_verified')}, ensure_ascii=False))


if __name__ == '__main__':
    main()
