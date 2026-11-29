#!/usr/bin/env python3
"""Explicit ENOSPC recovery: retain lost attempt 164; execute only original jobs 165..281."""
import argparse
import collections
import contextlib
import datetime
import errno
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

import audit_campaign as audit

LOCK_PATH = Path('/tmp/nazo-state-round5-timing.lock')
FIRST_UNSTARTED = 165
LOST_ID = '164'
INTERRUPTED_SHA = 'c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157'
RESERVE_PATH = None
RESERVE_RELEASED = False


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def directory_sync(path):
    fd = os.open(path, os.O_DIRECTORY | os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def persist_retry(operation):
    """Retry only persistence after releasing our own preallocated space."""
    global RESERVE_RELEASED
    try:
        return operation()
    except OSError as error:
        if error.errno != errno.ENOSPC or RESERVE_PATH is None or not RESERVE_PATH.exists():
            raise
        RESERVE_PATH.unlink()
        RESERVE_RELEASED = True
        directory_sync(RESERVE_PATH.parent)
        print(json.dumps(dict(event='released_own_emergency_reserve', bytes=64 * 1024 * 1024,
                              persistence_retry_only=True)), flush=True)
        return operation()


def atomic_bytes(path, data, replace=False):
    temporary = path.with_name(path.name + '.pending')
    if not replace:
        audit.require(not path.exists(), 'refusing to overwrite checkpoint: ' + str(path))

    def persist():
        # A previous attempt may have renamed successfully before directory fsync failed.
        if path.exists() and not replace:
            audit.require(path.read_bytes() == data, 'retry found different persisted bytes')
            directory_sync(path.parent)
            return
        with temporary.open('wb') as output:
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temporary, path)
        directory_sync(path.parent)

    persist_retry(persist)


def checkpoint(path, data, replace=False):
    atomic_bytes(path, (json.dumps(data, indent=2, sort_keys=True) + '\n').encode(), replace)


def file_ref(path):
    stat = path.stat()
    return dict(path=str(path.resolve()), sha256=audit.digest(path), bytes=stat.st_size,
                observed_mtime_utc=datetime.datetime.fromtimestamp(stat.st_mtime, datetime.timezone.utc).isoformat())


@contextlib.contextmanager
def common_lock(purpose):
    before = time.monotonic()
    info = dict(path=str(LOCK_PATH), purpose=purpose, wait_started_utc=utc())
    with LOCK_PATH.open('a+b') as handle:
        print(json.dumps(dict(event='waiting_common_lock', purpose=purpose)), flush=True)
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        opened, named = os.fstat(handle.fileno()), LOCK_PATH.stat()
        audit.require((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino), 'common lock path was replaced')
        info.update(acquired_utc=utc(), wait_seconds=time.monotonic() - before, device=opened.st_dev,
                    inode=opened.st_ino, path_inode_before=named.st_ino, held=True)
        try:
            yield info
        finally:
            named = LOCK_PATH.stat()
            info.update(released_utc=utc(), path_inode_after=named.st_ino,
                        same_inode_after=(opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino))
            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)
    audit.require(info['same_inode_after'], 'common lock inode changed during protected interval')


def check_sources(root, plan_path, build_path):
    plan, build = audit.read_json(plan_path), audit.read_json(build_path)
    audit.check_plan(plan)
    audit.require(build['features'] == [] and build['source_unchanged'] is True, 'normal build is required')
    audit.require(build['plan_sha256'] == audit.digest(plan_path), 'original plan/build binding differs')
    for name, wanted in build['source_sha256'].items():
        path = Path(name)
        audit.require(audit.digest(path if path.is_absolute() else root / path) == wanted, 'frozen source differs: ' + name)
    binary = Path(build['binary']).resolve()
    audit.require(audit.digest(binary) == build['binary_sha256'], 'original executable changed')
    return plan, build, binary


def inspect_prefix(args, plan, build):
    manifest = audit.read_json(args.original / 'manifest.json')
    audit.require(manifest['plan'] == plan and manifest['plan_sha256'] == audit.digest(args.plan) and
                  manifest['build_receipt_sha256'] == audit.digest(args.build_receipt) and
                  manifest['binary_sha256'] == build['binary_sha256'], 'interrupted segment identity differs')
    audit.require(not (args.original / 'receipt.json').exists(), 'unexpected completed original receipt; investigate first')
    interrupted = args.recovery / 'interrupted.gz'
    audit.require(audit.digest(interrupted) == INTERRUPTED_SHA, 'interrupted archive differs from reported incident')
    audit.require(audit.digest(args.original / 'runs.jsonl.gz') == INTERRUPTED_SHA, 'original damaged archive changed')
    log = args.progress_log.read_text()
    progress = []
    for line in log.splitlines():
        if line.startswith('{'):
            row = json.loads(line)
            if 'job' in row:
                progress.append(row)
    audit.require([r['job'] for r in progress] == [j['id'] for j in plan['jobs'][:164]] and
                  all(r['ok'] is True for r in progress), 'original progress is not successful 000..163')
    audit.require('line 114, in main' in log and 'zipped.write(line)' in log and
                  '[Errno 28] No space left on device' in log, 'I/O attempt-boundary evidence differs')
    counts = collections.defaultdict(int, process_minus_worker_cpu_ns=[], minimum_phase_ns=1 << 64)
    raw, records, operations = hashlib.sha256(), 0, 0
    with args.prefix.open('rb') as stream:
        for index, line in enumerate(stream):
            audit.require(index < 164 and line.endswith(b'\n'), 'prefix contains unexpected/incomplete record')
            raw.update(line)
            record, job = json.loads(line), plan['jobs'][index]
            audit.require(record['job'] == job and 'error' not in record and record['exit_code'] == 0,
                          'prefix is not an exact successful planned attempt')
            audit.require(record['command'] == [str(Path(build['binary']).resolve()), *job['args']], 'prefix command differs')
            audit.require(hashlib.sha256(record['stdout'].encode()).hexdigest() == record['stdout_sha256'], 'prefix stdout SHA differs')
            row = audit.check_row(job, json.loads(record['stdout']), counts)
            operations += row['operations']
            records += 1
    audit.require(records == 164 and plan['jobs'][164]['id'] == LOST_ID, 'unexpected recovered prefix boundary')
    return dict(prefix=file_ref(args.prefix), recovered_records=records, recovered_operations=operations,
                raw_prefix_sha256=raw.hexdigest(), interrupted_archive=file_ref(interrupted),
                partial_record=file_ref(args.recovery / 'partial-record.bin'), progress_log=file_ref(args.progress_log),
                original_manifest=file_ref(args.original / 'manifest.json'),
                lost_attempt=plan['jobs'][164], lost_attempt_status='archival_result_unavailable', engine_status='unknown',
                attempt_evidence='last printed job 163; frozen runner line 114 writes job 164 only after subprocess handling; no later job can start',
                original_protocol='nonexclusive_observational', original_adoption_eligible=False,
                absolute_per_job_measurement_times_available=False,
                observed_other_unlocked_window_utc=['2026-11-29T16:52:22Z', '2026-11-29T16:54:47Z'],
                protocol_source='https://github.com/nazozero/nazo-state/issues/42#issuecomment-7259316295',
                timestamp_limit='file mtimes and elapsed progress are evidence bounds, not exact per-operation UTC times')


def save_record(path, record):
    raw = (json.dumps(record, separators=(',', ':')) + '\n').encode()
    atomic_bytes(path, gzip.compress(raw, compresslevel=1, mtime=0))
    return hashlib.sha256(raw).hexdigest()


def main():
    global RESERVE_PATH
    root = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=root)
    parser.add_argument('--plan', type=Path, default=root / 'research/33-full-engine-round8/PLAN.json')
    parser.add_argument('--build-receipt', type=Path, default=root / 'research/33-full-engine-round8/audit/BUILD_normal.json')
    parser.add_argument('--original', type=Path, default=root / 'research/33-full-engine-round8/results/campaign')
    parser.add_argument('--recovery', type=Path, default=Path('/tmp/nazo-p8-recovery-9a14c82de1a3'))
    parser.add_argument('--prefix', type=Path, default=Path('/tmp/nazo-p8-recovery-9a14c82de1a3/valid-prefix.jsonl'))
    parser.add_argument('--progress-log', type=Path, default=root.parent / 'campaign-progress.log')
    parser.add_argument('--out', type=Path, default=Path('/tmp/nazo-p8-io-suffix-9a14c82de1a3'))
    parser.add_argument('--active-budget-seconds', type=int, default=1800)
    parser.add_argument('--minimum-free-mib', type=int, default=256)
    args = parser.parse_args()
    for name in ('root', 'plan', 'build_receipt', 'original', 'recovery', 'prefix', 'progress_log', 'out'):
        setattr(args, name, getattr(args, name).resolve())
    audit.require(args.out.is_relative_to(Path('/tmp')) and not args.out.exists(), 'fresh /tmp output directory required')
    audit.require(args.active_budget_seconds > 0 and args.minimum_free_mib >= 256, 'invalid operational limits')
    child_affinity = os.sched_getaffinity(0)
    audit.require(0 in child_affinity and len(child_affinity) >= 9, 'start controller with original full CPU affinity')
    os.sched_setaffinity(0, {0})
    with common_lock('io-recovery-source-and-prefix-validation'):
        plan, build, binary = check_sources(args.root, args.plan, args.build_receipt)
        incident = inspect_prefix(args, plan, build)
    args.out.mkdir()
    (args.out / 'jobs').mkdir()
    RESERVE_PATH = args.out / 'io-emergency-reserve.bin'
    with RESERVE_PATH.open('xb') as reserve:
        os.posix_fallocate(reserve.fileno(), 0, 64 * 1024 * 1024)
        os.fsync(reserve.fileno())
    directory_sync(args.out)
    manifest = dict(kind='explicit_io_recovery', schema=1, created_at_utc=utc(),
                    original_plan=file_ref(args.plan), original_build_receipt=file_ref(args.build_receipt),
                    plan=plan, source_commit=build['source_commit'], source_sha256=build['source_sha256'],
                    binary=str(binary), binary_sha256=build['binary_sha256'], features=[], incident=incident,
                    remaining_jobs=plan['jobs'][FIRST_UNSTARTED:], first_unstarted_id='165', never_rerun_ids=[j['id'] for j in plan['jobs'][:165]],
                    not_a_rebuild=True, original_plan_unchanged=True, execution_controller_changed=True,
                    original_segment='original_nonexclusive', suffix_segment='io_recovery_locked',
                    common_lock_path=str(LOCK_PATH), lock_scope='each complete subprocess including setup, measurement, teardown and result checkpoint',
                    protocol_amended_after_original_incident=True, do_not_pool_segments_for_adoption=True,
                    process_timeout_seconds=plan['per_process_timeout_seconds'], active_budget_seconds=args.active_budget_seconds,
                    budget_scope='sum of subprocess wall intervals; shared-lock wait and result processing are excluded',
                    controller_cpu=0, child_initial_affinity=sorted(child_affinity),
                    output_capture='communicate pipes into memory; raw stdout fsync before JSON audit',
                    emergency_reserve_bytes=64 * 1024 * 1024,
                    controller_sha256=audit.digest(__file__))
    checkpoint(args.out / 'manifest.json', manifest)
    attempted, completed, failed, process_seconds = [], [], [], 0.0
    state = dict(kind='explicit_io_recovery_checkpoint', original_unavailable_ids=[LOST_ID], attempted_ids=attempted,
                 completed_ids=completed, failures=failed, process_seconds=process_seconds, complete=False)
    checkpoint(args.out / 'checkpoint.json', state)
    for job in plan['jobs'][FIRST_UNSTARTED:]:
        if process_seconds >= args.active_budget_seconds:
            state['stopped_before_unstarted_job'] = dict(id=job['id'], reason='active process budget exhausted')
            break
        folder = args.out / 'jobs' / job['id']
        folder.mkdir()
        command = [str(binary), *job['args']]
        record = dict(job=job, command=command, segment='io_recovery_locked')
        with common_lock('original-job-' + job['id']) as lock_info:
            audit.require(shutil.disk_usage(args.out).free >= args.minimum_free_mib * 1024 * 1024,
                          'insufficient /tmp space before starting the next job')
            audit.require(shutil.disk_usage(args.root).free >= args.minimum_free_mib * 1024 * 1024,
                          'insufficient workspace space before starting the next job')
            checkpoint(folder / 'attempt-start.json', dict(job=job, command=command, reserved_at_utc=utc(),
                       never_retry=True, binary_sha256=build['binary_sha256'], lock_at_reservation=dict(lock_info)))
            attempted.append(job['id'])
            state.update(attempted_ids=list(attempted), in_flight_id=job['id'], updated_at_utc=utc())
            checkpoint(args.out / 'checkpoint.json', state, replace=True)
            record['process_started_utc'] = utc()
            before = time.monotonic()
            # This controller is single-threaded. Restore only the child's inherited
            # affinity so its unchanged harness still discovers the original CPUs.
            proc = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=args.root,
                                    preexec_fn=lambda: os.sched_setaffinity(0, child_affinity))
            record['process_pid'] = proc.pid
            try:
                stdout, stderr = proc.communicate(timeout=plan['per_process_timeout_seconds'])
                record['exit_code'] = proc.returncode
            except subprocess.TimeoutExpired:
                proc.kill()
                stdout, stderr = proc.communicate()
                record.update(exit_code=proc.returncode, timed_out=True, error='subprocess timeout')
            record['process_ended_utc'] = utc()
            record['runner_wall_seconds'] = time.monotonic() - before
            process_seconds += record['runner_wall_seconds']
            # Both streams remain in memory until all writes succeed; ENOSPC can
            # consume the reserve and retry these writes, never the subprocess.
            atomic_bytes(folder / 'stdout.txt', stdout)
            atomic_bytes(folder / 'stderr.txt', stderr)
            record['stdout'] = stdout.decode('utf-8', errors='replace')
            record['stderr'] = stderr.decode('utf-8', errors='replace')
            record['stdout_sha256'] = hashlib.sha256(record['stdout'].encode()).hexdigest()
            record['stdout_file_sha256'] = audit.digest(folder / 'stdout.txt')
            record['stderr_file_sha256'] = audit.digest(folder / 'stderr.txt')
            try:
                audit.require(record['exit_code'] == 0 and 'error' not in record, 'process exit/timeout failure')
                counts = collections.defaultdict(int, process_minus_worker_cpu_ns=[], minimum_phase_ns=1 << 64)
                audit.check_row(job, json.loads(record['stdout']), counts)
            except (audit.AuditError, KeyError, TypeError, ValueError) as error:
                record['error'] = str(error)
            record['lock'] = dict(lock_info)
            raw_sha = save_record(folder / 'record.json.gz', record)
            checkpoint(folder / 'result.json', dict(job_id=job['id'], raw_record_sha256=raw_sha,
                       record_sha256=audit.digest(folder / 'record.json.gz'), stdout_file_sha256=record['stdout_file_sha256'],
                       stderr_file_sha256=record['stderr_file_sha256'], status='failed' if 'error' in record else 'success',
                       process_started_utc=record['process_started_utc'], process_ended_utc=record['process_ended_utc']))
        checkpoint(folder / 'lock-release.json', lock_info)
        if 'error' in record:
            failed.append(dict(id=job['id'], error=record['error']))
        else:
            completed.append(job['id'])
        state.update(attempted_ids=list(attempted), completed_ids=list(completed), failures=list(failed),
                     in_flight_id=None, process_seconds=process_seconds, updated_at_utc=utc(),
                     emergency_reserve_released=RESERVE_RELEASED)
        checkpoint(args.out / 'checkpoint.json', state, replace=True)
        print(json.dumps(dict(job=job['id'], ok='error' not in record, completed=len(completed),
                              process_seconds=round(process_seconds, 3), lock_wait_seconds=round(lock_info['wait_seconds'], 3))), flush=True)
    with common_lock('io-recovery-final-source-check'):
        check_sources(args.root, args.plan, args.build_receipt)
    state.update(complete=len(completed) == len(plan['jobs']) - FIRST_UNSTARTED and not failed,
                 source_unchanged=True, binary_unchanged=True, ended_at_utc=utc(),
                 measurements_complete_for_original_plan=False, accounting_expected_unavailable_ids=[LOST_ID])
    checkpoint(args.out / 'checkpoint.json', state, replace=True)
    checkpoint(args.out / 'receipt.json', state)
    print(json.dumps(state, indent=2))
    raise SystemExit(0 if state['complete'] else 1)


if __name__ == '__main__':
    main()
