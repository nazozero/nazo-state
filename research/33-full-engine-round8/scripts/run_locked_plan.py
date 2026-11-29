#!/usr/bin/env python3
"""Execute a new frozen plan with whole-process coordination and per-job receipts.

This is not a resumer: a pre-existing output directory is rejected. Original
round-8 I/O recovery has its own explicit attempt ledger and runner.
"""
import argparse
import csv
from datetime import datetime, timezone
import errno
import fcntl
import gzip
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def utc():
    return datetime.now(timezone.utc).isoformat()


def json_bytes(value):
    return (json.dumps(value, separators=(',', ':')) + '\n').encode()


def write_atomic(path, data, reserve):
    """An emergency reserve protects the already executed subprocess result."""
    temporary = path.with_name(path.name + '.tmp')
    for attempt in range(2):
        try:
            with temporary.open('wb') as output:
                output.write(data)
                output.flush()
                os.fsync(output.fileno())
            os.replace(temporary, path)
            directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
            return
        except OSError as error:
            if error.errno != errno.ENOSPC or attempt or not reserve.exists():
                raise
            reserve.unlink()
    raise AssertionError('unreachable')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--plan', required=True)
    parser.add_argument('--build-receipt', required=True)
    parser.add_argument('--out', required=True)
    parser.add_argument('--diagnostic', action='store_true')
    parser.add_argument('--gate-receipt')
    parser.add_argument('--check-only', action='store_true')
    args = parser.parse_args()
    plan = json.loads(Path(args.plan).read_text())
    build = json.loads(Path(args.build_receipt).read_text())
    binary = Path(build['binary']).resolve()
    sources = build['source_sha256']
    assert all(sha(path) == value for path, value in sources.items())
    assert sha(binary) == build['binary_sha256']
    assert build['features'] == (['phases'] if args.diagnostic else [])
    assert build['rustc'].startswith('rustc 1.100.0 ')
    if not args.diagnostic:
        assert sha(args.plan) == build['plan_sha256']
    assert plan['total_processes'] == len(plan['jobs'])
    assert len({job['id'] for job in plan['jobs']}) == len(plan['jobs'])
    if args.gate_receipt:
        gate = json.loads(Path(args.gate_receipt).read_text())
        assert gate.get('complete') or gate.get('all_original_jobs_accounted_for'), gate
    if args.check_only:
        print(json.dumps(dict(verified=True, jobs=len(plan['jobs']),
            plan_sha256=sha(args.plan), binary_sha256=sha(binary))))
        return
    runner_path = Path(__file__).with_name('run_campaign.py')
    spec = importlib.util.spec_from_file_location('frozen_runner', runner_path)
    original = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(original)
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=False)
    (out / 'records').mkdir()
    reserve = out / 'emergency-reserve.bin'
    with reserve.open('xb') as output:
        os.posix_fallocate(output.fileno(), 0, 64 * 1024 * 1024)
    child_affinity = set(os.sched_getaffinity(0))
    assert set(range(9)) <= child_affinity
    os.sched_setaffinity(0, {0})
    lock_path = Path('/tmp/nazo-state-round5-timing.lock')
    manifest = dict(plan=plan, plan_sha256=sha(args.plan),
        build_receipt_sha256=sha(args.build_receipt), binary_sha256=sha(binary),
        source_commit=build.get('source_commit'), source_sha256=sources,
        runner_sha256=sha(__file__), started_utc=utc(),
        protocol='full subprocess under common advisory flock; not physical exclusivity',
        diagnostic=args.diagnostic, lock_path=str(lock_path), coordinator_cpu=0,
        child_initial_affinity=sorted(child_affinity), controller_affinity=[0],
        gate_receipt_sha256=sha(args.gate_receipt) if args.gate_receipt else None)
    write_atomic(out / 'manifest.json', json_bytes(manifest), reserve)
    done, failures, ledger, rows = [], [], [], []
    stop_launching = False
    active_seconds = 0.0
    total_start = time.monotonic()
    budget = plan.get('total_active_budget_seconds', plan.get('total_budget_seconds'))
    raw_hash = hashlib.sha256()
    for job in plan['jobs']:
        if stop_launching or not reserve.exists():
            failures.append(dict(id=job['id'], error='storage/protocol guard stopped before launch; not attempted'))
            break
        if active_seconds > budget:
            failures.append(dict(id=job['id'], error='active budget reached; not attempted'))
            break
        waiting_at = utc()
        wait_start = time.monotonic()
        with lock_path.open('a+b') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            stat = os.fstat(lock.fileno())
            assert (stat.st_dev, stat.st_ino) == (lock_path.stat().st_dev, lock_path.stat().st_ino)
            acquired = utc()
            lock_wait = time.monotonic() - wait_start
            entry = dict(id=job['id'], status='attempting', lock_wait_started_utc=waiting_at,
                lock_acquired_utc=acquired, lock_wait_seconds=lock_wait,
                lock_dev=stat.st_dev, lock_inode=stat.st_ino, runner_pid=os.getpid())
            ledger.append(entry)
            write_atomic(out / 'attempt-ledger.json', json_bytes(ledger), reserve)
            if not reserve.exists():
                entry.update(status='not_launched', reason='attempt checkpoint consumed emergency reserve')
                failures.append(dict(id=job['id'], error=entry['reason'], attempted=False))
                write_atomic(out / 'attempt-ledger.json', json_bytes(ledger), reserve)
                break
            before = time.monotonic()
            record = dict(job=job, command=[str(binary), *job['args']],
                protocol='cooperative-flock-full-subprocess', process_started_utc=utc())
            try:
                proc = subprocess.run(record['command'], text=True, capture_output=True,
                    timeout=plan['per_process_timeout_seconds'],
                    preexec_fn=lambda: os.sched_setaffinity(0, child_affinity))
                record.update(exit_code=proc.returncode, stdout=proc.stdout, stderr=proc.stderr)
                assert proc.returncode == 0, f'process exit {proc.returncode}: {proc.stderr[-1000:]}'
                row = json.loads(proc.stdout)
                if args.diagnostic:
                    assert row['phases'] is not None and row['census'] is None
                    for role in ['read', 'write']:
                        for sample in row['phases'][role]['slowest_joint_samples']:
                            if sample['pre_ns'] is not None:
                                assert sample['pre_ns'] + sample['callback_ns'] + sample['post_ns'] == sample['wall_ns']
                    # All normal operation counts/oracles still apply; only the
                    # diagnostic feature marker differs in the copied object.
                    normal_view = dict(row, phases=None)
                    original.validate(job, normal_view)
                else:
                    original.validate(job, row)
                rows.append(original.flatten(job, row))
                done.append(job['id'])
            except Exception as error:
                record['error'] = str(error)
                if isinstance(error, subprocess.TimeoutExpired):
                    record.update(stdout=(error.stdout or b'').decode(errors='replace'),
                        stderr=(error.stderr or b'').decode(errors='replace'), timed_out=True)
                failures.append(dict(id=job['id'], error=str(error)))
            record.update(runner_wall_seconds=time.monotonic() - before, process_exited_utc=utc())
            try:
                named_after = lock_path.stat()
                inode_after = named_after.st_ino
                lock_stable = (stat.st_dev, stat.st_ino) == (named_after.st_dev, named_after.st_ino)
            except OSError as error:
                inode_after = None
                lock_stable = False
                record['lock_path_observation_error'] = str(error)
            record['lock_path_stable_after_child'] = lock_stable
            if not lock_stable:
                record['protocol_error'] = 'common lock path changed during subprocess'
                failures.append(dict(id=job['id'], error=record['protocol_error'], engine_failure=False))
                stop_launching = True
            active_seconds += record['runner_wall_seconds']
            record['stdout_sha256'] = hashlib.sha256(record.get('stdout', '').encode()).hexdigest()
            line = json_bytes(record)
            raw_hash.update(line)
            filename = f"records/{job['id']}.json.gz"
            write_atomic(out / filename, gzip.compress(line, compresslevel=9, mtime=0), reserve)
            entry.update(status='recorded', result_ok='error' not in record,
                protocol_ok=lock_stable, lock_inode_after=inode_after,
                record_path=filename, record_sha256=sha(out / filename),
                raw_line_sha256=hashlib.sha256(line).hexdigest(), stdout_sha256=record['stdout_sha256'],
                process_exited_utc=record['process_exited_utc'], lock_release_boundary_utc=utc())
            write_atomic(out / 'attempt-ledger.json', json_bytes(ledger), reserve)
            fcntl.flock(lock, fcntl.LOCK_UN)
        print(json.dumps(dict(job=job['id'], case=job['case'], backend=job['backend'],
            phase=job['phase'], repeat=job['repeat'], ok='error' not in record and 'protocol_error' not in record,
            process_s=round(record['runner_wall_seconds'], 3), active_s=round(active_seconds, 2),
            lock_wait_s=round(lock_wait, 2))), flush=True)
    # Canonical single-member gzip is a derived, reproducible view of immutable
    # per-job records. It is packed losslessly only after every record is durable.
    with lock_path.open('a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        archive = out / 'runs.jsonl.gz'
        with archive.open('xb') as disk, gzip.GzipFile(fileobj=disk, mode='wb', mtime=0, compresslevel=9) as zipped:
            for entry in ledger:
                if entry['status'] != 'recorded':
                    continue
                payload = (out / entry['record_path']).read_bytes()
                assert hashlib.sha256(payload).hexdigest() == entry['record_sha256']
                line = gzip.decompress(payload)
                assert hashlib.sha256(line).hexdigest() == entry['raw_line_sha256']
                zipped.write(line)
                zipped.flush()
        text_buffer = io.StringIO(newline='')
        if rows:
            writer = csv.DictWriter(text_buffer, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
        write_atomic(out / 'summary.csv', text_buffer.getvalue().encode(), reserve)
        unchanged = all(sha(path) == value for path, value in sources.items())
        plan_unchanged = sha(args.plan) == manifest['plan_sha256']
        build_unchanged = sha(args.build_receipt) == manifest['build_receipt_sha256']
        binary_unchanged = sha(binary) == build['binary_sha256']
        receipt = dict(expected=plan['total_processes'], completed=len(done), completed_ids=done,
            failures=failures, plan_sha256=sha(args.plan), build_receipt_sha256=sha(args.build_receipt),
            binary_sha256=build['binary_sha256'], source_unchanged=unchanged,
            source_changed=[path for path, value in sources.items() if sha(path) != value],
            binary_unchanged=binary_unchanged, raw_sha256=raw_hash.hexdigest(),
            plan_unchanged=plan_unchanged, build_receipt_unchanged=build_unchanged,
            archive_sha256=sha(archive), summary_sha256=sha(out / 'summary.csv'),
            ledger_sha256=sha(out / 'attempt-ledger.json'), diagnostic=args.diagnostic,
            wall_seconds=time.monotonic() - total_start, active_seconds=active_seconds,
            completed_utc=utc(), total_completed_operations=sum(row['operations'] for row in rows),
            protocol=manifest['protocol'], complete=len(done) == plan['total_processes'] and not failures and unchanged and binary_unchanged and plan_unchanged and build_unchanged)
        write_atomic(out / 'receipt.json', json_bytes(receipt), reserve)
        reserve.unlink(missing_ok=True)
    print(json.dumps(receipt), flush=True)
    if not receipt['complete']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
