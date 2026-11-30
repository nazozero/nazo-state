#!/usr/bin/env python3
"""Functional keep-callers/abort checks. No output is a performance ranking."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time


def check(condition, message):
    if not condition:
        raise ValueError(message)


def role_counts(work, worker, count):
    period = {'changing_write': [1], 'mixed50': [0, 1], 'mixed_tx': [1, 2, 0, 0]}[work]
    full, remainder = divmod(count, len(period))
    return [full * period.count(role) + sum(period[(step + worker) % len(period)] == role for step in range(remainder))
            for role in range(3)]


def validate(report, mode, work, threads, count, keys, pass_name):
    check(report['data_valid'] and report['config']['stop_mode'] == mode, 'invalid success report')
    check(report['config']['fault_kind'] == 'none', 'successful fault-injected report')
    check(report['oracle']['live_full_payload_keys'] == report['oracle']['recovered_full_payload_keys'] == keys,
          'full payload oracle missing')
    check(report['oracle']['clean_reopen'] and report['oracle']['exact_version_counters'], 'recovery oracle missing')
    check(len(report['workers']) == threads, 'worker missing')
    stop = report['stop']
    check(not stop['aborted'] and stop['thresholds_reached'] == threads, 'stop protocol incomplete')
    check(sorted(w['threshold_ordinal'] for w in report['workers']) == list(range(1, threads + 1)), 'quota registered more or less than once')
    expected = [0, 0, 0]
    for worker in report['workers']:
        actual = worker['actual_operations']
        check(actual >= count and (mode != 'fixed' or actual == count), 'worker quota failed')
        counts = role_counts(work, worker['worker_id'], actual)
        check(worker['roles'] == counts and worker['error'] is None, 'actual role loop mismatch')
        expected = [a + b for a, b in zip(expected, counts)]
        check(0 <= worker['start_ns'] <= worker['threshold_ns'] <= worker['end_ns'], 'worker threshold timing mismatch')
        if mode == 'keep-callers':
            check(worker['threshold_ns'] <= stop['common_stop_ns'] <= worker['stop_observed_ns'] <= worker['end_ns'],
                  'worker stopped before common stop')
        else:
            check(worker['stop_observed_ns'] is None, 'fixed mode observed common stop')
    check(report['operations'] == sum(expected), 'actual operation denominator mismatch')
    check(report['logical_mutations'] == report['oracle']['logical_mutation_count'] == expected[1] + 2 * expected[2], 'ledger mismatch')
    check(report['worker_service_wall_ns'] == max(w['end_ns'] for w in report['workers']), 'service wall mismatch')
    check(report['worker_cpu_ns'] == sum(w['thread_cpu_ns'] for w in report['workers']), 'worker CPU mismatch')
    check(report['cpu_window_wall_ns'] >= report['worker_service_wall_ns'], 'CPU window too short')
    if mode == 'keep-callers':
        check(stop['common_stop_drain_ns'] == report['last_worker_end_ns'] - stop['common_stop_ns'], 'common stop drain mismatch')
    else:
        check(stop['common_stop_ns'] is None and stop['common_stop_drain_ns'] is None, 'fixed mode common stop present')
    samples, bounds = report['memory_samples'], report['memory_samples_bounds_ns']
    check(len(samples) == len(bounds) == report['memory_sample_count'] >= 2, 'memory populations differ')
    for sample, (began, ended) in zip(samples, bounds):
        check([sample['start_ns'], sample['end_ns']] == [began, ended] and 0 <= began <= ended <= report['cpu_window_wall_ns'],
              'memory sample outside CPU window')
    for metric in ['rss_kib', 'pss_kib']:
        values = [sample[metric] for sample in samples]
        check(all(v is not None for v in values), 'memory measurement unavailable')
        check(report['sampled_peak'][metric] == max(values) and report['memory_after'][metric] == values[-1], 'memory peak cannot be reconstructed')
    for index, name in enumerate(['read', 'write', 'transaction']):
        role = report['roles'][name]
        check(role['operations'] == expected[index], 'aggregate role mismatch')
        for boundary in ['request', 'api']:
            hist = role[boundary]
            check(hist['samples'] == (expected[index] if pass_name == 'latency' else 0), 'histogram excludes real extra requests')
            check(sum(b[1] for b in hist['buckets']) == hist['samples'], 'smoke histogram count invalid')
            check((hist['p999_ns'] is not None) == (hist['samples'] >= hist['p999_min_samples']),
                  'smoke P99.9 qualification differs from actual population')
    return report['operations'] - threads * count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline-build', type=Path, required=True)
    parser.add_argument('--candidate-build', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    (args.out / 'data').mkdir()
    cpus = sorted(os.sched_getaffinity(0))[:4]
    check(len(cpus) == 4, 'four CPUs unavailable')
    builds = {name: json.loads((directory / 'build.json').read_text()) for name, directory in
              [('baseline', args.baseline_build), ('candidate', args.candidate_build)]}
    for name in ['main.rs', 'Cargo.toml', 'Cargo.lock']:
        key = 'research/persistence-sync-concurrency/bench/' + name
        check(builds['baseline']['source_files'][key] == builds['candidate']['source_files'][key], 'smoke harness identities differ')
    cases = []
    for variant in builds:
        for work in ['changing_write', 'mixed50', 'mixed_tx']:
            for threads in [1, 4]:
                cases.append((variant, 'keep-callers', work, threads, 64, 'latency', 'none'))
        for threads in [1, 4]:
            cases.append((variant, 'keep-callers', 'mixed_tx', threads, 4096, 'latency', 'none'))
        cases += [(variant, 'fixed', 'changing_write', 1, 64, 'throughput', 'none'),
                  (variant, 'fixed', 'mixed_tx', 4, 4096, 'latency', 'none')]
        for kind in ['error', 'panic', 'cancel', 'setup-panic']:
            cases.append((variant, 'keep-callers', 'mixed_tx', 4, 64, 'latency', kind))
    checks, total_extra = [], 0
    for variant, mode, work, threads, payload, pass_name, fault in cases:
        build = builds[variant]
        label = f'{variant}-{mode}-{work}-t{threads}-s{payload}-{pass_name}-{fault}'
        directory = args.out / 'data' / label
        command = [build['binary'], '--engine', 'nazo', '--stop-mode', mode,
                   '--work', work, '--threads', str(threads), '--payload', str(payload), '--pass', pass_name,
                   '--operations', '32', '--keys', '16', '--seed', '49', '--directory', str(directory),
                   '--cpus', ','.join(map(str, cpus)), '--fault-kind', fault, '--fault-worker', '0', '--fault-after', '3']
        receipt = dict(id=label, argv=command, ranking_eligible=False, binary_sha256=build['binary_sha256'],
                       expected_success=fault == 'none', timeout_seconds=20)
        with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            check(hashlib.sha256(Path(build['binary']).read_bytes()).hexdigest() == build['binary_sha256'], 'smoke ELF changed')
            receipt['start_utc_ns'] = time.time_ns()
            try:
                proc = subprocess.run(command, capture_output=True, text=True, timeout=20)
                receipt.update(returncode=proc.returncode, stdout=proc.stdout, stderr=proc.stderr)
            except subprocess.TimeoutExpired as exc:
                def partial(value):
                    return value.decode(errors='replace') if isinstance(value, bytes) else value
                receipt.update(returncode=None, incomplete=True, error=str(exc), stdout=partial(exc.stdout), stderr=partial(exc.stderr))
                (args.out / (label + '.json')).write_text(json.dumps(receipt, indent=2))
                raise
            receipt['end_utc_ns'] = time.time_ns()
        receipt_path = args.out / (label + '.json')
        receipt_path.write_text(json.dumps(receipt, indent=2))
        if fault == 'none':
            check(proc.returncode == 0, f'{label} failed; see raw receipt')
            total_extra += validate(json.loads(proc.stdout), mode, work, threads, 32, 16, pass_name)
            check(not directory.exists(), 'success left own WAL directory')
        else:
            check(proc.returncode != 0 and not proc.stdout.strip(), 'failed worker emitted success data')
            progress = []
            for line in proc.stderr.splitlines():
                try:
                    value = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if isinstance(value, dict) and value.get('kind') == 'worker_abort':
                    progress.append(value)
            check(len(progress) == 1, 'abort progress not reported')
            failure = progress[0]
            check(failure['aborted'] and not failure['data_valid'] and failure['completed_workers'] == threads,
                  'worker abort did not drain all peers')
            check(failure['thresholds_reached'] < threads and failure['common_stop_ns'] == 0,
                  'fault reached a false all-workers-complete stop')
            check(all(w['error'] is not None for w in failure['workers']), 'peer did not observe abort')
            # Only this newly-created smoke directory is removed, after the raw
            # failure, progress and return code are preserved above.
            if directory.exists():
                shutil.rmtree(directory)
            receipt['cleanup'] = 'own negative-control WAL removed after failure receipt and progress retained'
            receipt_path.write_text(json.dumps(receipt, indent=2))
        checks.append(dict(id=label, passed=True, expected_failure=fault != 'none'))
        print(label, 'PASS', flush=True)
    check(total_extra > 0, 'no smoke exercised real operations after a worker reached quota')
    summary = dict(ranking_eligible=False, checks=checks, positive_cases=sum(not x['expected_failure'] for x in checks),
                   expected_failure_cases=sum(x['expected_failure'] for x in checks), successful_extra_operations=total_extra,
                   builds=builds, runner_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest())
    (args.out / 'summary.json').write_text(json.dumps(summary, indent=2))
    print(json.dumps({k: summary[k] for k in ['ranking_eligible', 'positive_cases', 'expected_failure_cases', 'successful_extra_operations']}))


if __name__ == '__main__':
    main()
