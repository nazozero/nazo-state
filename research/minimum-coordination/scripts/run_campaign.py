#!/usr/bin/env python3
"""One finite, source-bound campaign; keep every run and exact histograms."""
import argparse
import ctypes
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import resource
import statistics
import struct
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def capture(command):
    return subprocess.check_output(command, cwd=REPO, text=True).strip()

def dump(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')

def source_paths():
    files = []
    for base in [ROOT / 'harness', ROOT / 'controls', REPO / 'research/local-frontier/inline-prototype']:
        files += [base / 'Cargo.toml', base / 'Cargo.lock']
        files += sorted((base / 'src').rglob('*.rs'))
    files += sorted((REPO / 'src').glob('*.rs'))
    files += [REPO / 'Cargo.toml', REPO / 'Cargo.lock', ROOT / 'PLAN.json', Path(__file__)]
    return sorted(set(files))

def environment():
    pmu = {'available': False, 'reason': 'not x86_64'}
    if platform.machine() == 'x86_64':
        attr = ctypes.create_string_buffer(128)
        struct.pack_into('IIQ', attr, 0, 0, 128, 0)
        struct.pack_into('Q', attr, 40, (1 << 5) | (1 << 6))
        libc = ctypes.CDLL(None, use_errno=True)
        fd = libc.syscall(298, ctypes.byref(attr), 0, -1, -1, 0)
        error = ctypes.get_errno()
        pmu = {'available': fd >= 0, 'event': 'cycles/self/exclude_kernel+hv',
               'errno': error if fd < 0 else None}
        if fd >= 0:
            os.close(fd)
    return {'utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
            'kernel': platform.platform(), 'affinity': sorted(os.sched_getaffinity(0)),
            'cpuinfo_first': Path('/proc/cpuinfo').read_text().split('\n\n')[0],
            'pmu': pmu, 'physical_exclusivity_verified': False,
            'numa_placement_verified': False}

def metrics(row, process_cpu_s):
    count = row['completed_reads'] + row['completed_writes']
    result = {name: row[name] for name in ['ops_per_s', 'lifecycle_ops_per_s',
              'phase_cpu_ns_per_op', 'phase_ns', 'phase_cpu_ns', 'lifecycle_ns',
              'lifecycle_cpu_ns', 'full_lifecycle_ns', 'full_lifecycle_cpu_ns',
              'setup_ns', 'prepare_ns', 'validation_ns', 'drop_ns']}
    result['active_cores'] = row['phase_cpu_ns'] / row['phase_ns']
    result['lifecycle_cpu_ns_per_op'] = row['lifecycle_cpu_ns'] / count
    result['full_cpu_ns_per_op'] = row['full_lifecycle_cpu_ns'] / count
    result['full_ops_per_s'] = count * 1e9 / row['full_lifecycle_ns']
    result['process_cpu_ns_per_op'] = process_cpu_s * 1e9 / count
    for stage in ['before', 'ready', 'after_drop']:
        for name, value in row['memory_' + stage].items():
            result[stage + '_' + name] = value
    result['ready_rss_delta_kib'] = row['memory_ready']['rss_kib'] - row['memory_before']['rss_kib']
    result['ready_pss_delta_kib'] = row['memory_ready']['pss_kib'] - row['memory_before']['pss_kib']
    finish = [w['finish_ns'] for w in row['workers']]
    result['worker_finish_min_ns'] = min(finish)
    result['worker_finish_max_ns'] = max(finish)
    result['worker_finish_ratio'] = max(finish) / min(finish)
    result['max_start_lag_ns'] = max(w['start_lag_ns'] for w in row['workers'])
    result['worker_cpu_ns_sum'] = sum(w['cpu_ns'] for w in row['workers'])
    for role in ['read', 'write']:
        for name, value in row[role + '_latency'].items():
            if name != 'histogram':
                result[role + '_' + name] = value
    return result

def summarize(records, out):
    groups = {}
    for record in records:
        if record['status'] != 'ok':
            continue
        row = json.loads(gzip.decompress((out / record['stdout']).read_bytes()))
        key = (record['condition'], record['backend'], record['pass'])
        groups.setdefault(key, []).append(metrics(row, record['process_cpu_s']))
    summaries = []
    for (condition, backend, which), rows in sorted(groups.items()):
        summary = {'condition': condition, 'backend': backend, 'pass': which, 'repeats': len(rows)}
        for name in rows[0]:
            values = [row[name] for row in rows]
            if all(value is None for value in values):
                summary[name] = None
            else:
                assert all(isinstance(value, (int, float)) and math.isfinite(value) for value in values)
                summary[name] = {'median': statistics.median(values), 'min': min(values), 'max': max(values)}
        summaries.append(summary)
    return summaries

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--rustc', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    plan = json.loads((ROOT / 'PLAN.json').read_text())
    assert not args.out.exists(), 'never overwrite a campaign'
    paths = source_paths()
    for path in paths:
        rel = str(path.relative_to(REPO))
        subprocess.run(['git', 'ls-files', '--error-unmatch', rel], cwd=REPO,
                       check=True, stdout=subprocess.DEVNULL)
        assert subprocess.check_output(['git', 'show', 'HEAD:' + rel], cwd=REPO) == path.read_bytes(), rel
    source = {str(path.relative_to(REPO)): sha(path) for path in paths}
    binary = sha(args.binary)
    admission = json.loads((ROOT / 'harness/ADMISSION.json').read_text())
    assert binary == admission['binary_sha256'] and admission['passed']
    # An admitted binary must match these compiled inputs, not merely an old
    # binary hash whose corresponding source was subsequently edited.
    admitted = admission['source_sha256']
    compiled = {path for path in source if path.endswith('.rs') or path.endswith('Cargo.toml')}
    assert compiled <= admitted.keys(), 'compiled source absent from admission'
    for path, value in admitted.items():
        assert sha(REPO / path) == value, f'admission source changed: {path}'
    compiler = capture([str(args.rustc), '-Vv'])
    assert compiler.startswith('rustc 1.100.0 ')
    args.out.mkdir(parents=True)
    (args.out / 'raw').mkdir()
    receipt = {'source_commit': capture(['git', 'rev-parse', 'HEAD']),
               'source_tree': capture(['git', 'rev-parse', 'HEAD^{tree}']),
               'sources': source, 'binary': str(args.binary.resolve()),
               'binary_sha256': binary, 'rustc': compiler, 'plan': plan,
               'environment': environment()}
    dump(args.out / 'receipt.json', receipt)
    rng = random.Random(plan['seed'])
    schedule = []
    for repeat in range(plan['repeats']):
        cases = plan['conditions'].copy()
        rng.shuffle(cases)
        for index, case in enumerate(cases):
            backends = case['backends']
            shift = repeat * len(backends) // plan['repeats']
            order = backends[shift:] + backends[:shift]
            passes = ['throughput', 'latency'] if (index + repeat) % 2 == 0 else ['latency', 'throughput']
            for pi, which in enumerate(passes):
                for backend in order if pi == 0 else reversed(order):
                    schedule.append((repeat, case, which, backend))
    dump(args.out / 'schedule.json', [{'repeat': r, 'condition': c['name'], 'pass': p, 'backend': b}
                                    for r, c, p, b in schedule])
    began = time.monotonic()
    records = []
    with (args.out / 'runs.jsonl').open('w') as log:
        for number, (repeat, case, which, backend) in enumerate(schedule):
            remaining = plan['budget_seconds'] - (time.monotonic() - began)
            if remaining <= 0:
                break
            command = [str(args.binary.resolve()), backend, case['operation'], case['pattern'],
                       str(case['threads']), str(case[which + '_operations']),
                       str(case['read_percent']), str(case['bytes']), which, str(case['keys'])]
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            start = time.monotonic()
            try:
                result = subprocess.run(command, capture_output=True,
                                        timeout=min(plan['process_timeout_seconds'], remaining))
                stdout, stderr, code = result.stdout, result.stderr, result.returncode
            except subprocess.TimeoutExpired as error:
                stdout, stderr, code = error.stdout or b'', error.stderr or b'', None
            finished = time.monotonic()
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            path = f'raw/{number:04}.json.gz'
            (args.out / path).write_bytes(gzip.compress(stdout, mtime=0))
            record = {'number': number, 'repeat': repeat, 'condition': case['name'],
                      'backend': backend, 'pass': which, 'command': command[1:], 'returncode': code,
                      'wall_s': finished - start,
                      'process_cpu_s': after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime,
                      'stdout': path, 'stdout_sha256': hashlib.sha256(stdout).hexdigest(),
                      'stderr': stderr.decode(errors='replace'), 'status': 'ok' if code == 0 else 'failed'}
            if code == 0:
                try:
                    row = json.loads(stdout)
                    expected = {'backend': backend, 'operation': case['operation'],
                                'pattern': case['pattern'], 'threads': case['threads'],
                                'operations_per_thread': case[which + '_operations'],
                                'read_percent': case['read_percent'], 'payload_bytes': case['bytes'],
                                'keys': case['keys'], 'pass': which}
                    assert all(row[key] == value for key, value in expected.items())
                    assert row['correct'] and row['coordinator_pin_ok']
                    assert len(row['workers']) == case['threads']
                    assert all(w['pin_ok'] and w['operations'] == case[which + '_operations']
                               for w in row['workers'])
                    count = case[which + '_operations'] * case['threads']
                    assert row['completed_reads'] == count * case['read_percent'] // 100
                    assert row['completed_writes'] == count - row['completed_reads']
                except Exception as error:
                    record['status'] = 'invalid'
                    record['validation_error'] = repr(error)
            records.append(record)
            log.write(json.dumps(record, sort_keys=True) + '\n')
            log.flush()
            if (number + 1) % 12 == 0 or record['status'] != 'ok':
                print(f'{number+1}/{len(schedule)} processes; elapsed {time.monotonic()-began:.1f}s; latest {record["status"]}', flush=True)
    receipt['elapsed_seconds'] = time.monotonic() - began
    receipt['processes_expected'] = len(schedule)
    receipt['processes_completed'] = len(records)
    receipt['failures'] = sum(record['status'] != 'ok' for record in records)
    receipt['complete'] = len(records) == len(schedule)
    receipt['sources_unchanged'] = all(sha(REPO / path) == value for path, value in source.items())
    receipt['binary_unchanged'] = sha(args.binary) == binary
    dump(args.out / 'summary.json', summarize(records, args.out))
    dump(args.out / 'receipt.json', receipt)
    assert receipt['complete'] and receipt['failures'] == 0
    assert receipt['sources_unchanged'] and receipt['binary_unchanged']
    print(f'complete: {len(records)} processes in {receipt["elapsed_seconds"]:.1f}s', flush=True)

if __name__ == '__main__':
    main()
