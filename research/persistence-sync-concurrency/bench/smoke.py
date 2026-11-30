"""Small functional/measurement-invariant checks; outputs are not rankings."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

def validate(r, work, threads, count, keys, pass_name):
    assert r['data_valid'] and r['operations'] == threads * count
    assert r['oracle']['live_full_payload_keys'] == r['oracle']['recovered_full_payload_keys'] == keys
    assert r['oracle']['clean_reopen'] and not r['oracle']['sigkill']
    assert len(r['workers']) == threads
    expected = [0, 0, 0]
    for worker in range(threads):
        actual = [0, 0, 0]
        for i in range(count):
            role = 1 if work == 'changing_write' else (i + worker) % 2 if work == 'mixed50' else [1, 2, 0, 0][(i + worker) % 4]
            actual[role] += 1
        assert r['workers'][worker]['worker_id'] == worker
        assert r['workers'][worker]['roles'] == actual
        assert 0 <= r['workers'][worker]['start_ns'] <= r['workers'][worker]['end_ns']
        expected = [a + b for a, b in zip(expected, actual)]
    assert r['logical_mutations'] == expected[1] + 2 * expected[2]
    assert r['worker_service_wall_ns'] == max(w['end_ns'] for w in r['workers'])
    assert r['first_worker_end_ns'] == min(w['end_ns'] for w in r['workers'])
    assert r['drain_tail_ns'] == r['last_worker_end_ns'] - r['first_worker_end_ns']
    assert r['cpu_window_wall_ns'] >= r['worker_service_wall_ns']
    bounds = r['memory_samples_bounds_ns']
    assert len(bounds) == r['memory_sample_count'] >= 2
    assert all(0 <= a <= b <= r['cpu_window_wall_ns'] for a, b in bounds)
    for i, role in enumerate(['read', 'write', 'transaction']):
        entry = r['roles'][role]
        assert entry['operations'] == expected[i]
        for boundary in ['request', 'api']:
            h = entry[boundary]
            assert h['samples'] == (expected[i] if pass_name == 'latency' else 0)
            assert sum(bucket[1] for bucket in h['buckets']) == h['samples']
            assert h['p999_ns'] is None

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--baseline-build', type=Path, required=True)
    ap.add_argument('--candidate-build', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    args = ap.parse_args()
    args.out = args.out.resolve(); args.out.mkdir(parents=True, exist_ok=False)
    cpus = sorted(os.sched_getaffinity(0))[:4]
    assert len(cpus) == 4
    identities = {v: json.loads((b / 'build.json').read_text()) for v, b in
                  [('baseline', args.baseline_build), ('candidate', args.candidate_build), ('kevy', args.baseline_build)]}
    results = []
    for variant, build in identities.items():
        cases = [('changing_write', 1, 64, 'throughput'), ('changing_write', 4, 4096, 'latency'), ('mixed50', 4, 64, 'latency')]
        if variant != 'kevy':
            cases += [('mixed_tx', 4, 4096, 'latency'), ('mixed_tx', 1, 64, 'throughput')]
        for work, threads, payload, pass_name in cases:
            label = f'{variant}-{work}-{threads}-{payload}-{pass_name}'
            directory = args.out / label
            command = [build['binary'], '--engine', 'kevy' if variant == 'kevy' else 'nazo',
                       '--work', work, '--threads', str(threads), '--payload', str(payload), '--pass', pass_name,
                       '--operations', '32', '--keys', '16', '--seed', '49', '--directory', str(directory),
                       '--cpus', ','.join(map(str, cpus))]
            with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                assert hashlib.sha256(Path(build['binary']).read_bytes()).hexdigest() == build['binary_sha256']
                started = time.time_ns()
                p = subprocess.run(command, capture_output=True, text=True, timeout=120)
                rec = {'id': label, 'argv': command, 'start_utc_ns': started, 'end_utc_ns': time.time_ns(),
                       'returncode': p.returncode, 'stdout': p.stdout, 'stderr': p.stderr, 'ranking_eligible': False,
                       'binary_sha256': build['binary_sha256']}
            (args.out / (label + '.json')).write_text(json.dumps(rec, indent=2))
            assert p.returncode == 0, rec
            validate(json.loads(p.stdout), work, threads, 32, 16, pass_name)
            assert not directory.exists(), 'successful own WAL directory was not removed'
            results.append({'id': label, 'passed': True})
            print(label, 'PASS', flush=True)
    (args.out / 'summary.json').write_text(json.dumps({'ranking_eligible': False, 'checks': results, 'builds': identities}, indent=2))

if __name__ == '__main__':
    main()
