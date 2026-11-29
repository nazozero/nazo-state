#!/usr/bin/env python3
"""Independent ENOSPC recovery accounting, with one explicit unavailable attempt.

Never imports the recovery controller or runs a benchmark. Does not admit the
unlocked prefix as adoption evidence or pool measurements across protocol segments.
"""
import argparse
import collections
import csv
import datetime
import fcntl
import gzip
import hashlib
import itertools
import json
import math
import os
from pathlib import Path

import audit_campaign as base

LOCK = Path('/tmp/nazo-state-round5-timing.lock')
LOST = '164'
INTERRUPTED_SHA = 'c8a0f576e8ac27c9143f1e7c23b7ced048ee99a96e6b95ac53f1c7b04b535157'


def moment(text):
    value = datetime.datetime.fromisoformat(text)
    base.require(value.utcoffset() == datetime.timedelta(0), 'timestamp is not UTC')
    return value


def checked_file(reference, override=None):
    path = override or Path(reference['path'])
    base.require(base.digest(path) == reference['sha256'], 'evidence SHA differs: ' + str(path))
    if 'bytes' in reference:
        base.require(path.stat().st_size == reference['bytes'], 'evidence size differs: ' + str(path))
    return path


def check_record(job, record, counts):
    base.require(record['job'] == job and 'error' not in record and record['exit_code'] == 0,
                 'record is not a successful original planned attempt')
    base.require(record['command'][1:] == job['args'], 'record command arguments differ')
    base.require(hashlib.sha256(record['stdout'].encode()).hexdigest() == record['stdout_sha256'],
                 'stdout identity differs')
    return base.check_row(job, json.loads(record['stdout']), counts)


def audit_inputs(args):
    plan, build = base.read_json(args.plan), base.read_json(args.build_receipt)
    manifest = base.read_json(args.suffix / 'manifest.json')
    receipt = base.read_json(args.suffix / 'receipt.json')
    base.check_plan(plan)
    base.require(build['features'] == [] and build['source_unchanged'] is True and
                 build['rustc'].startswith(plan['compiler']), 'normal original build required')
    base.require(base.digest(args.plan) == build['plan_sha256'], 'original plan/build identity differs')
    base.require(manifest['kind'] == 'explicit_io_recovery' and manifest['plan'] == plan and
                 manifest['remaining_jobs'] == plan['jobs'][165:] and manifest['first_unstarted_id'] == '165',
                 'recovery changed the frozen plan or attempted suffix')
    base.require(manifest['never_rerun_ids'] == [j['id'] for j in plan['jobs'][:165]], 'never-rerun boundary differs')
    base.require(manifest['not_a_rebuild'] is True and manifest['original_plan_unchanged'] is True and
                 manifest['execution_controller_changed'] is True and manifest['do_not_pool_segments_for_adoption'] is True,
                 'recovery/protocol amendment is not explicitly disclosed')
    base.require(base.digest(checked_file(manifest['original_plan'], args.plan)) == base.digest(args.plan) and
                 base.digest(checked_file(manifest['original_build_receipt'], args.build_receipt)) == base.digest(args.build_receipt),
                 'recovery original inputs differ')
    for name in ('source_commit', 'source_sha256', 'binary_sha256', 'features'):
        base.require(manifest[name] == build[name], 'recovery changed original build: ' + name)
    for name, wanted in build['source_sha256'].items():
        path = Path(name)
        base.require(base.digest(path if path.is_absolute() else args.root / path) == wanted, 'frozen source differs: ' + name)
    binary = args.binary or Path(build['binary'])
    base.require(base.digest(binary) == build['binary_sha256'], 'original actual ELF differs')
    incident = manifest['incident']
    prefix = checked_file(incident['prefix'], args.prefix)
    interrupted = checked_file(incident['interrupted_archive'], args.interrupted_archive)
    partial = checked_file(incident['partial_record'], args.partial_record)
    progress_path = checked_file(incident['progress_log'], args.progress_log)
    original_manifest_path = checked_file(incident['original_manifest'], args.original_manifest)
    base.require(base.digest(interrupted) == INTERRUPTED_SHA, 'wrong interrupted original archive')
    original_manifest = base.read_json(original_manifest_path)
    base.require(original_manifest['plan'] == plan and original_manifest['build_receipt_sha256'] == base.digest(args.build_receipt) and
                 original_manifest['binary_sha256'] == build['binary_sha256'], 'original interrupted manifest differs')
    base.require(incident['lost_attempt'] == plan['jobs'][164] and incident['engine_status'] == 'unknown' and
                 incident['lost_attempt_status'] == 'archival_result_unavailable', 'lost attempt was relabeled')
    base.require(incident['original_protocol'] == 'nonexclusive_observational' and
                 incident['original_adoption_eligible'] is False, 'unlocked prefix misrepresented as exclusive evidence')
    progress_text = progress_path.read_text()
    progress = [json.loads(line) for line in progress_text.splitlines() if line.startswith('{')]
    progress = [row for row in progress if 'job' in row]
    base.require([r['job'] for r in progress] == [j['id'] for j in plan['jobs'][:164]] and
                 all(r['ok'] is True for r in progress), 'original progress boundary differs')
    base.require('line 114, in main' in progress_text and 'zipped.write(line)' in progress_text and
                 '[Errno 28] No space left on device' in progress_text, 'ENOSPC attempt-boundary evidence missing')
    ids = [j['id'] for j in plan['jobs'][165:]]
    base.require(receipt['attempted_ids'] == receipt['completed_ids'] == ids and receipt['failures'] == [] and
                 receipt['complete'] is True and receipt['in_flight_id'] is None, 'suffix incomplete or failed')
    base.require(receipt['source_unchanged'] is True and receipt['binary_unchanged'] is True and
                 receipt['measurements_complete_for_original_plan'] is False and
                 receipt['accounting_expected_unavailable_ids'] == [LOST], 'suffix completeness disclosure differs')
    base.require(base.read_json(args.suffix / 'checkpoint.json') == receipt, 'final checkpoint/receipt differ')
    base.require(manifest['common_lock_path'] == str(LOCK) and manifest['controller_cpu'] == 0 and
                 manifest['emergency_reserve_bytes'] == 64 * 1024 * 1024, 'required lock/controller/reserve protocol differs')
    base.require(manifest['process_timeout_seconds'] == plan['per_process_timeout_seconds'], 'process timeout changed')
    base.require(base.digest(args.root / 'research/33-full-engine-round8/audit/io_recovery_campaign.py') == manifest['controller_sha256'],
                 'recovery controller source differs from its launch identity')
    counts = collections.defaultdict(int, process_minus_worker_cpu_ns=[], minimum_phase_ns=1 << 64)
    rows, ledger, by_id, record_artifacts = [], [], {}, {}
    prefix_hash = hashlib.sha256()
    with prefix.open('rb') as stream:
        for index, raw in enumerate(stream):
            base.require(index < 164 and raw.endswith(b'\n'), 'unexpected/incomplete recovered prefix record')
            prefix_hash.update(raw)
            record, job = json.loads(raw), plan['jobs'][index]
            base.require(record['command'][0] == str(Path(build['binary']).resolve()), 'prefix ELF path differs')
            row = check_record(job, record, counts)
            row.update(segment='original_nonexclusive', comparison_scope='nonexclusive_observational')
            rows.append(row)
            by_id[job['id']] = row
            ledger.append(dict(id=job['id'], status='verified_success', segment='original_nonexclusive',
                               adoption_eligible=False, raw_record_sha256=hashlib.sha256(raw).hexdigest(),
                               stdout_sha256=record['stdout_sha256'], verified_completed_operations=row['operations']))
    base.require(len(rows) == incident['recovered_records'] == 164 and
                 prefix_hash.hexdigest() == incident['raw_prefix_sha256'], 'recovered prefix identity/count differs')
    base.require(sum(r['operations'] for r in rows) == incident['recovered_operations'], 'prefix operation accounting differs')
    ledger.append(dict(id=LOST, status='archival_result_unavailable', segment='original_nonexclusive',
                       adoption_eligible=False, engine_status='unknown', verified_completed_operations=None,
                       planned_operations=int(plan['jobs'][164]['args'][4]) * int(plan['jobs'][164]['args'][5]),
                       evidence='ENOSPC at frozen runner zipped.write after subprocess handling; no recoverable result'))
    process_seconds, total_wait = 0.0, 0.0
    previous_release = None
    for job in plan['jobs'][165:]:
        folder = args.suffix / 'jobs' / job['id']
        compressed = folder / 'record.json.gz'
        raw = gzip.decompress(compressed.read_bytes())
        base.require(raw.endswith(b'\n') and raw.count(b'\n') == 1, 'suffix record framing differs')
        record = json.loads(raw)
        start, result, release = [base.read_json(folder / name) for name in ('attempt-start.json', 'result.json', 'lock-release.json')]
        base.require(result['status'] == 'success' and result['job_id'] == job['id'] and
                     result['raw_record_sha256'] == hashlib.sha256(raw).hexdigest() and
                     result['record_sha256'] == base.digest(compressed), 'per-job result checkpoint differs')
        base.require(start['job'] == job and start['command'] == record['command'] == [str(Path(build['binary']).resolve()), *job['args']] and
                     start['never_retry'] is True and start['binary_sha256'] == build['binary_sha256'], 'write-ahead attempt differs')
        for role in ('stdout', 'stderr'):
            data = (folder / (role + '.txt')).read_bytes()
            wanted = hashlib.sha256(data).hexdigest()
            base.require(wanted == record[role + '_file_sha256'] == result[role + '_file_sha256'] and
                         data == record[role].encode(), 'raw process stream identity differs: ' + role)
        lock = record['lock']
        base.require(lock == start['lock_at_reservation'] and all(release[k] == v for k, v in lock.items()),
                     'lock reservation/record/release evidence differs')
        base.require(lock['path'] == str(LOCK) and lock['held'] is True and release['same_inode_after'] is True and
                     lock['inode'] == lock['path_inode_before'] == release['path_inode_after'], 'lock inode coverage failed')
        acquired, reserved = moment(lock['acquired_utc']), moment(start['reserved_at_utc'])
        began, ended, released = moment(record['process_started_utc']), moment(record['process_ended_utc']), moment(release['released_utc'])
        base.require(moment(lock['wait_started_utc']) <= acquired <= reserved <= began <= ended <= released,
                     'process falls outside common-lock UTC interval')
        base.require(previous_release is None or previous_release <= acquired, 'suffix subprocess protection intervals overlap')
        previous_release = released
        base.require(math.isfinite(lock['wait_seconds']) and lock['wait_seconds'] >= 0, 'invalid lock waiting interval')
        total_wait += lock['wait_seconds']
        base.require(record['segment'] == 'io_recovery_locked' and record['process_pid'] > 0, 'suffix segment/PID missing')
        base.require(result['process_started_utc'] == record['process_started_utc'] and
                     result['process_ended_utc'] == record['process_ended_utc'], 'process time checkpoints differ')
        base.require(math.isfinite(record['runner_wall_seconds']) and record['runner_wall_seconds'] > 0, 'invalid process interval')
        process_seconds += record['runner_wall_seconds']
        row = check_record(job, record, counts)
        base.require(json.loads(record['stdout'])['allowed_cpus'] == manifest['child_initial_affinity'], 'child initial CPU affinity changed')
        row.update(segment='io_recovery_locked', comparison_scope='shared_lock_within_segment_only')
        rows.append(row)
        by_id[job['id']] = row
        ledger.append(dict(id=job['id'], status='verified_success', segment='io_recovery_locked',
                           adoption_status='not_determined_by_archive_audit', raw_record_sha256=hashlib.sha256(raw).hexdigest(),
                           stdout_sha256=record['stdout_sha256'], verified_completed_operations=row['operations'],
                           process_started_utc=record['process_started_utc'], process_ended_utc=record['process_ended_utc'],
                           common_lock_inode=lock['inode']))
        record_artifacts[job['id']] = {name: base.digest(folder / name) for name in
                                     ('attempt-start.json', 'record.json.gz', 'result.json', 'lock-release.json', 'stdout.txt', 'stderr.txt')}
    base.near(receipt['process_seconds'], process_seconds, 'active process budget accounting')
    base.require([r['id'] for r in ledger] == [j['id'] for j in plan['jobs']], 'original attempt ledger has gaps/duplicates')
    base.require(len(rows) == 281 and len(ledger) == 282, 'not exactly 281 results and one unavailable attempt')
    return plan, build, manifest, receipt, rows, ledger, by_id, record_artifacts, counts, total_wait


def paired_rows(plan, by_id):
    jobs = {(j['case'], j['phase'], j['repeat'], j['backend']): j for j in plan['jobs']}
    comparisons = []
    metrics = ('ops_per_s', 'phase_cpu_ns_per_op', 'read_p99_ns', 'write_p99_ns',
               'read_p999_ns', 'write_p999_ns', 'full_lifecycle_cpu_ns')
    for case in plan['cases']:
        for phase, repeat, backends in itertools.product(('throughput', 'latency'), range(plan['repeat_count']),
                                                       itertools.combinations(case['backends'], 2)):
            left_backend, right_backend = backends
            left_job, right_job = [jobs[case['name'], phase, repeat, b] for b in backends]
            left, right = by_id.get(left_job['id']), by_id.get(right_job['id'])
            missing = [j['id'] for j, row in ((left_job, left), (right_job, right)) if row is None]
            same_segment = not missing and left['segment'] == right['segment']
            available = not missing and same_segment
            row = dict(id=f"{case['name']}/{phase}/{repeat}/{left_backend}/{right_backend}",
                       case=case['name'], phase=phase, repeat=repeat, left_backend=left_backend,
                       right_backend=right_backend, left_id=left_job['id'], right_id=right_job['id'],
                       available=bool(available), missing_ids=','.join(missing),
                       reason='missing_archival_result' if missing else ('different_protocol_segments' if not same_segment else ''),
                       segment=left['segment'] if same_segment else None,
                       comparison_scope=left['comparison_scope'] if same_segment else 'excluded_from_paired_comparison')
            for metric in metrics:
                lv = left.get(metric) if left else None
                rv = right.get(metric) if right else None
                row['left_' + metric] = lv
                row['right_' + metric] = rv
                row[metric + '_right_over_left'] = rv / lv if available and lv is not None and rv is not None and lv != 0 else None
            comparisons.append(row)
    unavailable = [r for r in comparisons if not r['available']]
    base.require(len(unavailable) == 1 and unavailable[0]['missing_ids'] == LOST and
                 unavailable[0]['case'] == 'pair-vec64-hot' and unavailable[0]['phase'] == 'latency' and
                 unavailable[0]['repeat'] == 1, 'more than the one unavailable pair was excluded')
    return comparisons


def write_json(path, value):
    with path.open('x') as output:
        json.dump(value, output, indent=2, sort_keys=True)
        output.write('\n')


def write_csv(path, rows):
    with path.open('x', newline='') as output:
        writer = csv.DictWriter(output, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def main():
    root = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=root)
    parser.add_argument('--plan', type=Path, default=root / 'research/33-full-engine-round8/PLAN.json')
    parser.add_argument('--build-receipt', type=Path, default=root / 'research/33-full-engine-round8/audit/BUILD_normal.json')
    parser.add_argument('--suffix', type=Path, default=Path('/tmp/nazo-p8-io-suffix-9a14c82de1a3'))
    parser.add_argument('--out', type=Path, default=Path('/tmp/nazo-p8-io-audit-9a14c82de1a3'))
    for name in ('prefix', 'interrupted-archive', 'partial-record', 'progress-log', 'original-manifest', 'binary'):
        parser.add_argument('--' + name, type=Path)
    args = parser.parse_args()
    args.root, args.suffix, args.out = args.root.resolve(), args.suffix.resolve(), args.out.resolve()
    base.require(not args.out.exists(), 'audit output must be new; previous evidence is never overwritten')
    allowed = os.sched_getaffinity(0)
    os.sched_setaffinity(0, {0 if 0 in allowed else min(allowed)})
    with LOCK.open('a+b') as handle:
        print(json.dumps(dict(event='waiting_common_lock_for_independent_audit')), flush=True)
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        fdstat, named = os.fstat(handle.fileno()), LOCK.stat()
        base.require((fdstat.st_dev, fdstat.st_ino) == (named.st_dev, named.st_ino), 'audit lock inode differs')
        plan, build, manifest, receipt, rows, ledger, by_id, artifacts, counts, waits = audit_inputs(args)
        comparisons = paired_rows(plan, by_id)
        args.out.mkdir()
        write_csv(args.out / 'summary.csv', rows)
        write_csv(args.out / 'paired_summary.csv', comparisons)
        write_json(args.out / 'attempt-ledger.json', ledger)
        base.check_csv(args.out / 'summary.csv', rows, counts)
        base.check_csv(args.out / 'paired_summary.csv', comparisons, counts)
        gaps = counts.pop('process_minus_worker_cpu_ns')
        counts['minimum_process_minus_worker_cpu_ns'] = min(gaps)
        counts['maximum_process_minus_worker_cpu_ns'] = max(gaps)
        result = dict(status='passed_with_unavailable_attempt', schema=1, independent=True,
                      imported_recovery_controller=False, original_plan_processes=282, accounted_attempts=282,
                      verified_success_records=281, unavailable_attempts=[LOST], unavailable_engine_status='unknown',
                      measurements_complete=False, accounting_complete=True,
                      verified_completed_operations=sum(r['operations'] for r in rows),
                      original_planned_operations=plan['total_operations'],
                      unavailable_planned_operations=int(plan['jobs'][164]['args'][4]) * int(plan['jobs'][164]['args'][5]),
                      original_unlocked_records=164, suffix_locked_records=117,
                      do_not_pool_segments_for_adoption=True, exact_pair_rows=len(comparisons),
                      available_pair_rows=sum(r['available'] for r in comparisons),
                      unavailable_pair_rows=[{k: r[k] for k in ('case', 'phase', 'repeat', 'left_id', 'right_id', 'missing_ids')}
                                             for r in comparisons if not r['available']],
                      total_suffix_lock_wait_seconds=waits, metrics=dict(counts),
                      plan_sha256=base.digest(args.plan), build_receipt_sha256=base.digest(args.build_receipt),
                      binary_sha256=build['binary_sha256'], source_commit=build['source_commit'], source_sha256=build['source_sha256'],
                      recovery_manifest_sha256=base.digest(args.suffix / 'manifest.json'),
                      recovery_receipt_sha256=base.digest(args.suffix / 'receipt.json'),
                      controller_sha256=manifest['controller_sha256'],
                      independent_auditor_sha256=base.digest(__file__),
                      normal_audit_helper_sha256=base.digest(Path(base.__file__)),
                      prefix_sha256=manifest['incident']['raw_prefix_sha256'],
                      interrupted_archive_sha256=manifest['incident']['interrupted_archive']['sha256'],
                      suffix_artifact_sha256=artifacts,
                      summary_sha256=base.digest(args.out / 'summary.csv'),
                      paired_summary_sha256=base.digest(args.out / 'paired_summary.csv'),
                      attempt_ledger_sha256=base.digest(args.out / 'attempt-ledger.json'),
                      limitations=[
                          'Attempt 164 is known attempted; its exit status, correctness, counters and timings are unavailable. No metric is imputed.',
                          'The unlocked original prefix is nonexclusive observational evidence and cannot support causal adoption claims.',
                          'Suffix uses a later common-lock protocol. No cross-segment pooled adoption statistic is generated.',
                          'Within-segment pairs retain all available observations; only the pair containing unavailable 164 is excluded.',
                          'Shared advisory locking does not prove physical-host exclusivity or exclude unrelated uncoordinated workloads.',
                          'File mtimes and progress elapsed values do not establish exact absolute per-operation timing.',
                          'CPU/percentile accounting does not supply PMU coherence evidence, queueing SLOs or a linearizability history.'])
        write_json(args.out / 'IO_RECOVERY_AUDIT.json', result)
        named = LOCK.stat()
        base.require((fdstat.st_dev, fdstat.st_ino) == (named.st_dev, named.st_ino), 'audit lock replaced during inspection')
        fcntl.flock(handle.fileno(), fcntl.LOCK_UN)
    print(json.dumps({k: result[k] for k in ('status', 'accounted_attempts', 'verified_success_records',
                     'unavailable_attempts', 'verified_completed_operations', 'available_pair_rows', 'do_not_pool_segments_for_adoption')}, indent=2))


if __name__ == '__main__':
    main()
