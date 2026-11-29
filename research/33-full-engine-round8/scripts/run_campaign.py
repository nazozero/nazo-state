#!/usr/bin/env python3
"""Execute the frozen finite plan serially; retain every run and adverse result."""
import argparse
import csv
import gzip
import hashlib
import io
import json
from pathlib import Path
import subprocess
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def flatten(job, row):
    result = {k: job[k] for k in ['id', 'case', 'repeat', 'backend', 'phase']}
    for key in ['operations', 'completed_reads', 'completed_writes', 'phase_ns',
                'phase_cpu_ns', 'ops_per_s', 'phase_cpu_ns_per_op', 'setup_ns',
                'prepare_ns', 'validation_ns', 'drain_ns', 'drop_ns',
                'full_lifecycle_ns', 'full_lifecycle_cpu_ns']:
        result[key] = row[key]
    for role in ['read', 'write']:
        d = row[role+'_latency']
        for key in ['samples', 'p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns']:
            result[role+'_'+key] = d.get(key)
    for name in ['memory_before', 'memory_ready', 'memory_before_drop', 'memory_after_drop']:
        for key, value in row[name].items():
            result[name+'_'+key] = value
    for key in ['cpu_ns', 'voluntary_switches', 'involuntary_switches']:
        result['worker_'+key] = sum(w[key] for w in row['workers'])
    result['max_start_lag_ns'] = max(w['start_lag_ns'] for w in row['workers'])
    result['finish_spread_ns'] = max(w['finish_ns'] for w in row['workers']) - min(w['finish_ns'] for w in row['workers'])
    result['correct'] = row['correct']
    return result


def validate(job, row):
    args = job['args']
    for key, wanted in zip(['mode','backend','operation','pattern','threads',
                           'operations_per_thread','read_percent','payload_bytes',
                           'pass','keys','shards','payload_kind'], args):
        assert str(row[key]) == wanted, (key, row[key], wanted)
    count = int(args[4]) * int(args[5])
    assert row['operations'] == count
    assert row['completed_reads'] == count // 100 * int(args[6])
    assert row['completed_reads'] + row['completed_writes'] == count
    assert row['correct'] and row['census'] is None and row['phases'] is None
    assert row['coordinator_pin_ok'] and all(w['pin_ok'] for w in row['workers'])
    assert sum(w['reads'] for w in row['workers']) == row['completed_reads']
    assert sum(w['writes'] for w in row['workers']) == row['completed_writes']
    for role in ['read','write']:
        samples = row[role+'_latency']['samples']
        expected = row['completed_'+role+'s'] if job['phase'] == 'latency' else 0
        assert samples == expected, (role,samples,expected)
        assert sum(n for _,n in row[role+'_latency']['histogram']) == samples


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--binary', required=True)
    p.add_argument('--build-receipt', required=True)
    p.add_argument('--plan', default='research/33-full-engine-round8/PLAN.json')
    p.add_argument('--out', default='research/33-full-engine-round8/results/campaign')
    a = p.parse_args()
    plan_path, binary, out = Path(a.plan), Path(a.binary).resolve(), Path(a.out)
    plan = json.loads(plan_path.read_text())
    build = json.loads(Path(a.build_receipt).read_text())
    assert sha(binary) == build['binary_sha256']
    assert plan['total_processes'] == len(plan['jobs'])
    for path, wanted in build['source_sha256'].items():
        assert sha(path) == wanted, path
    assert sha(plan_path) == build['plan_sha256']
    assert build['features'] == [] and build['rustc'].startswith(plan['compiler'])
    out.mkdir(parents=True, exist_ok=True)
    archive = out/'runs.jsonl.gz'
    if archive.exists():
        raise RuntimeError('An existing campaign is never overwritten or resumed selectively.')
    (out/'manifest.json').write_text(json.dumps(dict(plan_sha256=sha(plan_path),
        build_receipt_sha256=sha(a.build_receipt), binary_sha256=sha(binary),
        source_commit=build['source_commit'], plan=plan), indent=2)+'\n')
    completed, failures, rows = [], [], []
    started = time.monotonic()
    raw_hash = hashlib.sha256()
    with archive.open('xb') as disk, gzip.GzipFile(fileobj=disk, mode='wb', mtime=0, compresslevel=9) as zipped:
        for job in plan['jobs']:
            if time.monotonic()-started > plan['total_budget_seconds']:
                failures.append(dict(id=job['id'], error='total budget reached; remaining jobs unrun'))
                break
            command = [str(binary), *job['args']]
            record = dict(job=job, command=command)
            before = time.monotonic()
            try:
                proc = subprocess.run(command, text=True, capture_output=True,
                    timeout=plan['per_process_timeout_seconds'])
                record.update(exit_code=proc.returncode, stdout=proc.stdout, stderr=proc.stderr)
                assert proc.returncode == 0, f'process exit {proc.returncode}: {proc.stderr[-1500:]}'
                row = json.loads(proc.stdout)
                validate(job, row)
                rows.append(flatten(job, row))
                completed.append(job['id'])
            except (subprocess.TimeoutExpired, AssertionError, ValueError, KeyError) as error:
                record['error'] = str(error)
                if isinstance(error, subprocess.TimeoutExpired):
                    record.update(stdout=(error.stdout or b'').decode(errors='replace'),
                                  stderr=(error.stderr or b'').decode(errors='replace'), timed_out=True)
                failures.append(dict(id=job['id'], error=str(error)))
            record['runner_wall_seconds'] = time.monotonic()-before
            record['stdout_sha256'] = hashlib.sha256(record.get('stdout','').encode()).hexdigest()
            line = (json.dumps(record,separators=(',',':'))+'\n').encode()
            raw_hash.update(line)
            zipped.write(line)
            zipped.flush()
            print(json.dumps(dict(job=job['id'],case=job['case'],backend=job['backend'],
                phase=job['phase'],repeat=job['repeat'],ok='error' not in record,
                wall_s=round(record['runner_wall_seconds'],3),elapsed_s=round(time.monotonic()-started,2))),flush=True)
    if rows:
        with (out/'summary.csv').open('w',newline='') as output:
            writer = csv.DictWriter(output,fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
    changed = [path for path,wanted in build['source_sha256'].items() if sha(path)!=wanted]
    binary_unchanged = sha(binary)==build['binary_sha256']
    receipt = dict(expected=plan['total_processes'],completed=len(completed),
        completed_ids=completed,failures=failures,source_changed=changed,
        binary_unchanged=binary_unchanged,
        raw_sha256=raw_hash.hexdigest(),archive_sha256=sha(archive),
        summary_sha256=sha(out/'summary.csv') if rows else None,
        wall_seconds=time.monotonic()-started,
        total_completed_operations=sum(row['operations'] for row in rows),
        complete=len(completed)==plan['total_processes'] and not failures and not changed and binary_unchanged)
    (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    print(json.dumps(receipt))
    if not receipt['complete']:
        raise SystemExit(1)


if __name__=='__main__':
    main()
