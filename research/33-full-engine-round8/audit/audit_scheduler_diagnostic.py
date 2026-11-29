#!/usr/bin/env python3
"""Independent scheduler/callback/record audit; never launches a measurement.

The completed formal panel requires the separately frozen static/build review.
--self-test exercises only small synthetic scheduler observations.
"""
import argparse
from collections import Counter
import copy
import csv
from datetime import datetime, timezone
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ROUND = HERE.parent
CORE_SHA = 'd282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f'
RUNNER_SHA = 'a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa'
C2_PLAN_SHA = '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'
if hashlib.sha256((HERE / 'audit_campaign.py').read_bytes()).hexdigest() != CORE_SHA:
    raise RuntimeError('independent numeric core changed')
SPEC = importlib.util.spec_from_file_location('independent_numeric_core', HERE / 'audit_campaign.py')
CORE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CORE)
require, digest, load = CORE.require, CORE.digest, CORE.read_json
COUNTER_FIELDS = ('runtime_ns', 'runqueue_wait_ns', 'timeslices')
PHASE_FIELDS = ('pre_callback_ns', 'callback_ns', 'post_callback_ns',
                'operation_wall_ns', 'operation_cpu_ns')
JOINT_FIELDS = ('pre_ns', 'callback_ns', 'post_ns', 'wall_ns', 'cpu_ns')
SELECTED = ('pair-scalar-hot8', 'pair-vec64-hot', 'pair-vec64-shard',
            'pair-vec64-disjoint', 'pair-inline4096-hot')


def unsigned(value, label):
    require(type(value) is int and 0 <= value < 1 << 64, label + ': not a u64')
    return value


def parse_counters(raw):
    if not isinstance(raw, str):
        return None
    fields = raw.split()
    if len(fields) != 3 or any(re.fullmatch(r'\+?[0-9]+', word) is None for word in fields):
        return None
    values = [int(word) for word in fields]
    return dict(zip(COUNTER_FIELDS, values)) if all(v < 1 << 64 for v in values) else None


def check_snapshot(snapshot, label):
    start = unsigned(snapshot['read_start_epoch_ns'], label + '.start')
    end = unsigned(snapshot['read_end_epoch_ns'], label + '.end')
    unsigned(snapshot['read_elapsed_ns'], label + '.elapsed')
    require(end >= start and snapshot['read_elapsed_ns'] == end - start, label + ': read bracket differs')
    parsed = parse_counters(snapshot['raw'])
    status, error = snapshot['status'], snapshot['error']
    if status == 'ok':
        require(parsed is not None and snapshot['counters'] == parsed and error is None,
                label + ': parsed raw counter identity differs')
        for field in COUNTER_FIELDS:
            unsigned(snapshot['counters'][field], label + '.' + field)
    elif status == 'parse_error':
        require(isinstance(snapshot['raw'], str) and parsed is None and snapshot['counters'] is None and
                isinstance(error, dict) and isinstance(error.get('message'), str) and error['message'],
                label + ': malformed parse-error observation')
    elif status == 'read_error':
        require(snapshot['raw'] is None and snapshot['counters'] is None and isinstance(error, dict) and
                isinstance(error.get('kind'), str) and isinstance(error.get('message'), str),
                label + ': malformed I/O-error observation')
        require(error['raw_os_error'] is None or type(error['raw_os_error']) is int,
                label + ': invalid OS error identity')
    else:
        raise CORE.AuditError(label + ': unknown snapshot status')
    return parsed


def check_scheduler(worker):
    observed, window = worker['scheduler'], worker['scheduler_phase_window']
    require(observed['path'] == '/proc/thread-self/schedstat' and observed['timing_admissible'] is False,
            'scheduler identity/admission marker differs')
    before, after = observed['before'], observed['after']
    b = check_snapshot(before, 'before')
    a = check_snapshot(after, 'after')
    expected_delta = None
    expected_error = None
    if b is None or a is None:
        expected_status = 'unavailable'
        require(isinstance(observed['error'], str) and observed['error'], 'missing unavailable explanation')
    else:
        regressed = next((f for f in COUNTER_FIELDS if a[f] < b[f]), None)
        if regressed:
            expected_status, expected_error = 'nonmonotonic', regressed + ' decreased'
        else:
            expected_status = 'ok'
            expected_delta = {f: a[f] - b[f] for f in COUNTER_FIELDS}
    require(observed['status'] == expected_status and observed['delta'] == expected_delta,
            'scheduler delta/status differs from raw snapshots')
    if expected_delta is not None:
        for field in COUNTER_FIELDS:
            unsigned(observed['delta'][field], 'delta.' + field)
    if expected_status != 'unavailable':
        require(observed['error'] == expected_error, 'scheduler checked-subtraction error differs')
    times = [worker['start_lag_ns'], before['read_start_epoch_ns'], before['read_end_epoch_ns'],
             window['before_cpu_read_start_epoch_ns'], window['before_cpu_read_end_epoch_ns'],
             window['loop_start_epoch_ns'], window['loop_end_epoch_ns'],
             window['after_cpu_read_start_epoch_ns'], window['after_cpu_read_end_epoch_ns'],
             after['read_start_epoch_ns'], after['read_end_epoch_ns'], worker['finish_ns']]
    for value in times:
        unsigned(value, 'ordered boundary timestamp')
    require(times == sorted(times), 'worker observation windows are reversed or do not enclose the loop')
    unsigned(window['before_thread_cpu_ns'], 'before thread CPU')
    unsigned(window['after_thread_cpu_ns'], 'after thread CPU')
    require(window['after_thread_cpu_ns'] >= window['before_thread_cpu_ns'] and
            window['after_thread_cpu_ns'] - window['before_thread_cpu_ns'] == worker['cpu_ns'],
            'worker CPU delta differs from bracketed observations')
    bracket = {'inner': after['read_start_epoch_ns'] - before['read_end_epoch_ns'],
               'outer': after['read_end_epoch_ns'] - before['read_start_epoch_ns']}
    require(observed['read_observation_bracket_ns'] == bracket, 'read-observation bracket arithmetic differs')
    for field in ('inner', 'outer'):
        unsigned(observed['read_observation_bracket_ns'][field], 'observation bracket.' + field)
    return dict(thread=worker['thread'], cpu=worker['cpu'], status=expected_status,
                before_status=before['status'], after_status=after['status'],
                loop_wall_ns=window['loop_end_epoch_ns'] - window['loop_start_epoch_ns'],
                thread_cpu_ns=worker['cpu_ns'], scheduler_delta=expected_delta,
                before_read_elapsed_ns=before['read_elapsed_ns'], after_read_elapsed_ns=after['read_elapsed_ns'],
                read_observation_bracket_ns=bracket)


def check_phases(job, phases, counts):
    require(phases['timing_admissible'] is False and 'systematic rather than random' in phases['sampling'],
            'phase sampling/admission marker differs')
    per, threads, percent = int(job['args'][5]), int(job['args'][4]), int(job['args'][6])
    per_worker = []
    for thread in range(threads):
        operations = range(0, per, 1024)
        reads = sum((op * 37 + thread * 17) % 100 < percent for op in operations)
        per_worker.append(dict(thread=thread, read=reads, write=len(operations) - reads))
    totals = {role: sum(w[role] for w in per_worker) for role in ('read', 'write')}
    output = {}
    for role in ('read', 'write'):
        observed, samples = phases[role], totals[role]
        unsigned(observed['samples'], role + '.samples')
        unsigned(observed['missing_callback_samples'], role + '.missing callbacks')
        require(observed['samples'] == samples and observed['missing_callback_samples'] == 0,
                role + ': native sample count or callback coverage differs')
        summaries = {}
        for field in PHASE_FIELDS:
            summaries[field] = CORE.check_histogram(observed[field], samples, role + '.' + field, counts)
            require(observed[field].get('p999_ns') is None, 'diagnostic unexpectedly claims admitted P99.9')
        weighted = {field: sum(v * n for v, n in observed[field]['histogram']) for field in PHASE_FIELDS}
        require(sum(weighted[f] for f in PHASE_FIELDS[:3]) == weighted['operation_wall_ns'],
                role + ': total sampled stage/wall conservation differs')
        joints = observed['slowest_joint_samples']
        require(isinstance(joints, list) and len(joints) == min(64, samples), role + ': top64 count differs')
        expected_top = []
        for value, n in reversed(observed['operation_wall_ns']['histogram']):
            expected_top.extend([value] * min(n, 64 - len(expected_top)))
            if len(expected_top) == 64:
                break
        require([j['wall_ns'] for j in joints] == expected_top, role + ': top64 wall ranks differ')
        for joint in joints:
            require(set(joint) == set(JOINT_FIELDS), role + ': joint sample schema differs')
            for key in JOINT_FIELDS:
                unsigned(joint[key], role + '.' + key)
            require(joint['pre_ns'] + joint['callback_ns'] + joint['post_ns'] == joint['wall_ns'],
                    role + ': actual within-operation stage sum differs')
            counts['joint_stage_checks'] += 1
        for field, joint_field in zip(PHASE_FIELDS, JOINT_FIELDS):
            available = dict(observed[field]['histogram'])
            used = Counter(j[joint_field] for j in joints)
            require(all(n <= available.get(v, 0) for v, n in used.items()),
                    role + ': top joint samples exceed a marginal histogram frequency')
        counts['sampled_operations'] += samples
        output[role] = dict(samples=samples, missing_callbacks=0, distributions=summaries,
                            stage_sum_ns=weighted, verified_top_joint_samples=len(joints))
    return dict(per_worker_expected_sample_counts=per_worker, roles=output,
                scope='Systematic sampled-operation ranks only; top64 has no worker/op identity. No per-tail scheduler join.')


def check_plan(plan, root):
    c2path, c1path = root / 'research/33-full-engine-round8/unlock-order/PLAN.json', root / 'research/33-full-engine-round8/PLAN.json'
    require(digest(c2path) == plan['parent_c2_plan_sha256'] == C2_PLAN_SHA, 'parent C2 plan differs')
    require(digest(c1path) == plan['parent_c1_plan_sha256'], 'parent C1 plan differs')
    c2 = {c['name']: c for c in load(c2path)['cases']}
    cases = [copy.deepcopy(c2[name]) for name in SELECTED]
    point = copy.deepcopy(next(c for c in load(c1path)['cases'] if c['name'] == 'point-hotread'))
    point['backends'] = ['baseline']
    cases.append(point)
    require(plan['cases'] == cases and (plan['case_count'], plan['repeat_count'], plan['total_processes']) == (6, 1, 16),
            'diagnostic condition/control selection differs')
    jobs, operations = [], 0
    for index, case in enumerate(cases):
        backends = case['backends']
        offset = index % len(backends)
        for backend in backends[offset:] + backends[:offset]:
            argv = [case['mode'], backend, case['operation'], case['pattern'], str(case['threads']),
                    str(case['ops']), str(case['read_percent']), str(case['bytes']), 'throughput',
                    str(case['keys']), str(case['shards']), case['payload']]
            jobs.append(dict(id=f'{len(jobs):03}', case=case['name'], backend=backend, attempt=0, repeat=0,
                             phase='throughput', diagnostic_kind='phase-boundary-schedstat', args=argv))
            operations += case['threads'] * case['ops']
    require(plan['jobs'] == jobs and operations == plan['total_operations'] == 23_600_000,
            'diagnostic fixed arguments/order/operation total differs')
    require(plan['features'] == ['phases'] and plan['per_process_timeout_seconds'] == 90 and
            plan['total_active_budget_seconds'] == 1440 and
            plan['shared_timing_lock'] == '/tmp/nazo-state-round5-timing.lock', 'diagnostic bounds/protocol differ')
    return operations


def timestamp(value):
    time = datetime.fromisoformat(value)
    require(time.tzinfo is not None and time.utcoffset().total_seconds() == 0, 'timestamp is not explicit UTC')
    return time


def audit(args):
    root, folder = args.root.resolve(), args.campaign.resolve()
    review = load(args.review)
    require(review['status'] == 'passed_frozen_source_and_build_review' and review['independent'] is True,
            'frozen diagnostic source/build review is not complete')
    require(review['auditor_sha256'] == digest(Path(__file__)) and review['numeric_core_sha256'] == CORE_SHA,
            'diagnostic independent auditor differs from reviewed bytes')
    require(digest(args.plan) == review['plan_sha256'] and digest(args.build_receipt) == review['build_receipt_sha256'],
            'diagnostic plan/build not frozen by independent review')
    plan, build = load(args.plan), load(args.build_receipt)
    planned_ops = check_plan(plan, root)
    require(build['status'] == 'passed_author_admission' and build['formal_panel_executed'] is False and
            build['original_inputs_unchanged'] is True and build['features'] == ['phases'], 'author admission differs')
    require(build['plan_sha256'] == review['plan_sha256'] and build['rustc'].startswith(plan['compiler']),
            'actual build plan/compiler differs')
    require(build['source_sha256'] == plan['source_sha256'] == review['source_sha256'], 'actual build source set differs')
    for name, wanted in review['source_sha256'].items():
        require(digest(root / name) == wanted, 'frozen diagnostic source changed: ' + name)
    original = root / 'research/33-full-engine-round8/scripts/run_campaign.py'
    runner = root / 'research/33-full-engine-round8/scripts/run_locked_plan.py'
    require(digest(original) == review['runtime_validation_sha256'] and digest(runner) == RUNNER_SHA,
            'reviewed controller dependency differs')
    binary = args.binary.resolve() if args.binary else root / build['binary']
    require(digest(binary) == build['binary_sha256'] == review['binary_sha256'], 'actual diagnostic ELF differs')
    manifest, receipt = load(folder / 'manifest.json'), load(folder / 'receipt.json')
    ledger = load(folder / 'attempt-ledger.json')
    require(manifest['plan'] == plan and manifest['plan_sha256'] == receipt['plan_sha256'] == review['plan_sha256'],
            'plan/manifest/receipt differ')
    require(manifest['build_receipt_sha256'] == receipt['build_receipt_sha256'] == review['build_receipt_sha256'],
            'build/manifest/receipt differ')
    require(manifest['source_sha256'] == build['source_sha256'] and manifest['source_commit'] == build.get('source_commit'),
            'manifest source binding differs')
    require(manifest['binary_sha256'] == receipt['binary_sha256'] == build['binary_sha256'], 'manifest ELF differs')
    require(manifest['runner_sha256'] == RUNNER_SHA and manifest['diagnostic'] is True and receipt['diagnostic'] is True,
            'wrong controller or nondiagnostic panel')
    require(manifest['protocol'] == receipt['protocol'] ==
            'full subprocess under common advisory flock; not physical exclusivity', 'protocol disclosure differs')
    require(manifest['lock_path'] == plan['shared_timing_lock'] and manifest['controller_affinity'] == [0] and
            manifest['coordinator_cpu'] == 0, 'controller lock/affinity differs')
    mask = manifest['child_initial_affinity']
    require(mask == sorted(set(mask)) and set(range(9)) <= set(mask), 'child affinity omits required CPUs')
    require(digest(folder / 'attempt-ledger.json') == receipt['ledger_sha256'], 'ledger SHA differs')
    require([e['id'] for e in ledger] == [j['id'] for j in plan['jobs']], 'formal diagnostic plan has gaps/duplicates')
    require({p.name for p in (folder / 'records').iterdir()} == {j['id'] + '.json.gz' for j in plan['jobs']},
            'per-job record files omitted or added')
    archive = folder / 'runs.jsonl.gz'
    require(digest(archive) == receipt['archive_sha256'], 'archive SHA differs')
    counts = dict(histograms=0, histogram_bins=0, latency_observations=0, percentile_checks=0,
                  p999_roles_admitted=0, arithmetic_formula_checks=0, csv_cells=0, csv_numeric_cells=0,
                  csv_null_cells=0, minimum_phase_ns=1 << 64, maximum_start_lag_fraction=0.0,
                  maximum_finish_spread_fraction=0.0, process_minus_worker_cpu_ns=[],
                  sampled_operations=0, joint_stage_checks=0)
    raw = hashlib.sha256()
    successful, failed, expected_csv, observations = [], [], [], []
    active, waiting, completed_ops, nrecords = 0.0, 0.0, 0, 0
    previous_release, identity = None, None
    with gzip.open(archive, 'rb') as stream:
        for index, line in enumerate(stream):
            require(index < 16 and line.endswith(b'\n'), 'extra/incomplete diagnostic record')
            nrecords += 1
            job, entry = plan['jobs'][index], ledger[index]
            require(entry['status'] == 'recorded' and entry['protocol_ok'] is True, 'unrecorded/protocol-invalid attempt')
            require(entry['record_path'] == f"records/{job['id']}.json.gz", 'record pathname differs')
            compressed = (folder / entry['record_path']).read_bytes()
            require(hashlib.sha256(compressed).hexdigest() == entry['record_sha256'] and
                    gzip.decompress(compressed) == line and hashlib.sha256(line).hexdigest() == entry['raw_line_sha256'],
                    'canonical/per-job/ledger record identities differ')
            raw.update(line)
            record = json.loads(line)
            require(record['job'] == job and record['command'] == [str((root / build['binary']).resolve()), *job['args']],
                    'frozen diagnostic argv differ')
            require(record['protocol'] == 'cooperative-flock-full-subprocess' and
                    record['lock_path_stable_after_child'] is True and 'protocol_error' not in record,
                    'missing full-process common-lock coverage')
            require(entry['lock_inode_after'] == entry['lock_inode'], 'lock inode changed during child')
            current = (entry['lock_dev'], entry['lock_inode'])
            identity = current if identity is None else identity
            require(current == identity, 'lock identity changed within panel')
            times = [timestamp(entry['lock_wait_started_utc']), timestamp(entry['lock_acquired_utc']),
                     timestamp(record['process_started_utc']), timestamp(record['process_exited_utc']),
                     timestamp(entry['lock_release_boundary_utc'])]
            require(times == sorted(times) and (previous_release is None or previous_release <= times[0]),
                    'lock/process boundaries reversed or overlapping')
            require(entry['process_exited_utc'] == record['process_exited_utc'], 'exit observation differs')
            previous_release = times[-1]
            for value in (record['runner_wall_seconds'], entry['lock_wait_seconds']):
                require(type(value) in (int, float) and 0 <= value < float('inf'), 'nonfinite/negative interval')
            active += record['runner_wall_seconds']
            waiting += entry['lock_wait_seconds']
            require(isinstance(record['stdout'], str) and hashlib.sha256(record['stdout'].encode()).hexdigest() == record['stdout_sha256'] == entry['stdout_sha256'],
                    'raw stdout identity differs')
            ok = 'error' not in record
            require(entry['result_ok'] is ok, 'ledger outcome differs from retained result')
            if not ok:
                failed.append(dict(id=job['id'], error=record['error']))
                observations.append(dict(id=job['id'], case=job['case'], backend=job['backend'],
                                         status='recorded_unsuccessful_observation', error=record['error'],
                                         exit_code=record.get('exit_code'), timed_out=record.get('timed_out', False)))
                continue
            require(record['exit_code'] == 0, 'successful record has nonzero exit')
            row = json.loads(record['stdout'])
            require(row['diagnostic_kind'] == 'phase-boundary-schedstat-with-callback-samples' and
                    row['timing_admissible'] is False and row['features'] == ['phases'] and
                    row['allowed_cpus'] == mask, 'diagnostic markers/child affinity differ')
            wanted = CORE.check_row(job, dict(row, phases=None), counts)
            phases = check_phases(job, row['phases'], counts)
            workers = [check_scheduler(w) for w in row['workers']]
            all_available = all(w['status'] == 'ok' for w in workers)
            cohort = {f: sum(w['scheduler_delta'][f] for w in workers) for f in COUNTER_FIELDS} if all_available else None
            observations.append(dict(id=job['id'], case=job['case'], backend=job['backend'], status='verified',
                                     workers=workers, phase_samples=phases, all_scheduler_deltas_available=all_available,
                                     sum_worker_scheduler_deltas=cohort,
                                     sum_worker_loop_wall_ns=sum(w['loop_wall_ns'] for w in workers),
                                     sum_worker_thread_cpu_ns=sum(w['thread_cpu_ns'] for w in workers),
                                     aggregation_scope='Sums are worker-time across overlapping intervals, not process elapsed time. Counter windows are not an additive wall-time partition.'))
            successful.append(job['id'])
            expected_csv.append(wanted)
            completed_ops += wanted['operations']
    require(nrecords == 16 and raw.hexdigest() == receipt['raw_sha256'], 'diagnostic complete-record stream differs')
    require(receipt['expected'] == 16 and receipt['completed'] == len(successful) and
            receipt['completed_ids'] == successful and receipt['failures'] == failed and
            receipt['total_completed_operations'] == completed_ops, 'receipt outcomes/operation total differ')
    for key in ('source_unchanged', 'binary_unchanged', 'plan_unchanged', 'build_receipt_unchanged'):
        require(receipt[key] is True, 'immutability gate failed: ' + key)
    require(receipt['source_changed'] == [] and receipt['complete'] is (len(successful) == 16 and not failed),
            'receipt completion claim differs')
    CORE.near(receipt['active_seconds'], active, 'diagnostic active interval sum')
    require(receipt['wall_seconds'] >= active + waiting, 'wall duration omits active/lock waits')
    require(digest(folder / 'summary.csv') == receipt['summary_sha256'], 'diagnostic summary SHA differs')
    if expected_csv:
        CORE.check_csv(folder / 'summary.csv', expected_csv, counts)
    else:
        require((folder / 'summary.csv').read_bytes() == b'', 'all-failed panel has fabricated CSV rows')
        counts['minimum_phase_ns'] = None
    gaps = counts.pop('process_minus_worker_cpu_ns')
    counts['process_minus_worker_cpu_ns_range'] = [min(gaps), max(gaps)] if gaps else None
    return dict(status='passed' if not failed else 'passed_with_recorded_unsuccessful_observations',
                independent=True, imported_runner_or_harness=False, audited_utc=datetime.now(timezone.utc).isoformat(),
                all_planned_outcomes_preserved=True, planned_processes=16, successful_processes=len(successful),
                planned_operations=planned_ops, completed_operations=completed_ops, failures=failed,
                scheduler_complete_processes=sum(o.get('all_scheduler_deltas_available', False) for o in observations),
                raw_sha256=receipt['raw_sha256'], archive_sha256=receipt['archive_sha256'],
                summary_sha256=receipt['summary_sha256'], ledger_sha256=receipt['ledger_sha256'],
                campaign_receipt_sha256=digest(folder / 'receipt.json'), review_sha256=digest(args.review),
                audit_source_sha256=digest(Path(__file__)), numeric_core_sha256=CORE_SHA,
                plan_sha256=review['plan_sha256'], build_receipt_sha256=review['build_receipt_sha256'],
                binary_sha256=review['binary_sha256'], metrics=counts, observations=observations,
                limits=['Diagnostic timing is not normal timing evidence.',
                        'Scheduler counter deltas span boundary observations with possible accounting lag.',
                        'Wall minus CPU or runqueue residual is not exact blocked time.',
                        'Systematic 1/1024 samples alias deterministic role/key schedules.',
                        'Top64 joint phase samples have no worker/op identity; no per-tail scheduler attribution.',
                        'Overlapping worker-time sums cannot be substituted for process wall time.',
                        'Advisory cooperation is not physical host exclusivity or coherence/PMU evidence.'])


def self_test():
    def snap(start, raw, status='ok'):
        return dict(read_start_epoch_ns=start, read_end_epoch_ns=start + 2, read_elapsed_ns=2,
                    status=status, raw=raw, counters=parse_counters(raw) if status == 'ok' else None,
                    error=None if status == 'ok' else dict(message='synthetic malformed value'))
    def worker(before, after):
        return dict(thread=0, cpu=1, start_lag_ns=0, finish_ns=100, cpu_ns=40,
                    scheduler_phase_window=dict(before_cpu_read_start_epoch_ns=10,
                         before_cpu_read_end_epoch_ns=12, loop_start_epoch_ns=15, loop_end_epoch_ns=70,
                         after_cpu_read_start_epoch_ns=72, after_cpu_read_end_epoch_ns=74,
                         before_thread_cpu_ns=100, after_thread_cpu_ns=140),
                    scheduler=dict(path='/proc/thread-self/schedstat', timing_admissible=False,
                         before=before, after=after, status='ok', delta=dict(runtime_ns=50, runqueue_wait_ns=20, timeslices=2),
                         error=None, read_observation_bracket_ns=dict(inner=76, outer=80)))
    good = worker(snap(2, '100 200 3\n'), snap(80, '150 220 5\n'))
    require(check_scheduler(good)['scheduler_delta']['runqueue_wait_ns'] == 20, 'valid snapshot failed')
    bad = copy.deepcopy(good)
    bad['scheduler']['delta']['runqueue_wait_ns'] = 21
    try:
        check_scheduler(bad)
    except CORE.AuditError:
        pass
    else:
        raise CORE.AuditError('fabricated runqueue delta accepted')
    regressed = copy.deepcopy(good)
    regressed['scheduler'].update(after=snap(80, '150 199 5\n'), status='nonmonotonic',
                                  delta=None, error='runqueue_wait_ns decreased')
    require(check_scheduler(regressed)['scheduler_delta'] is None, 'regression became a zero delta')
    missing = copy.deepcopy(good)
    missing['scheduler'].update(before=snap(2, '1 nope 3', 'parse_error'), status='unavailable',
                                delta=None, error='one or both snapshots unavailable')
    require(check_scheduler(missing)['status'] == 'unavailable', 'parse failure not retained')
    missing['scheduler']['before'].update(status='read_error', raw=None,
                                          error=dict(kind='NotFound', message='synthetic missing proc', raw_os_error=2))
    require(check_scheduler(missing)['status'] == 'unavailable', 'I/O failure not retained')
    require(parse_counters('0 0 0') == dict(runtime_ns=0, runqueue_wait_ns=0, timeslices=0) and
            parse_counters('1 -2 3') is None and parse_counters('18446744073709551616 2 3') is None,
            'zero/unsigned/overflow handling differs')
    def distribution(values):
        if not values:
            return dict(samples=0, histogram=[])
        return dict(samples=3, histogram=[[v, 1] for v in sorted(values)], p50_ns=sorted(values)[1],
                    p95_ns=max(values), p99_ns=max(values), p999_ns=None,
                    empirical_p999_ns=max(values), max_ns=max(values),
                    p999_minimum_100k=False, quantile='nearest-rank')
    columns = ([2, 3, 5], [7, 11, 13], [17, 19, 23], [26, 33, 41], [35, 40, 50])
    phase_fixture = dict(timing_admissible=False, sampling='synthetic systematic rather than random')
    for role in ('read', 'write'):
        values = columns if role == 'read' else ([],) * 5
        phase_fixture[role] = dict(samples=3 if role == 'read' else 0, missing_callback_samples=0,
                                  **{field: distribution(v) for field, v in zip(PHASE_FIELDS, values)},
                                  slowest_joint_samples=[dict(zip(JOINT_FIELDS, item))
                                                        for item in reversed(list(zip(*values)))])
    def histogram_counts():
        return dict(histograms=0, histogram_bins=0, latency_observations=0, percentile_checks=0,
                    p999_roles_admitted=0, joint_stage_checks=0, sampled_operations=0)
    job = dict(args=['native', 'baseline', 'point', 'hot', '1', '2049', '100', '64',
                     'throughput', '256', '16', 'vec'])
    checked = check_phases(job, phase_fixture, histogram_counts())
    require(checked['roles']['read']['samples'] == 3 and
            checked['roles']['read']['stage_sum_ns']['operation_cpu_ns'] == 125,
            'synthetic exact phases or different CPU/wall clock boundaries rejected')
    corrupt_joint = copy.deepcopy(phase_fixture)
    corrupt_joint['read']['slowest_joint_samples'][0]['callback_ns'] += 1
    try:
        check_phases(job, corrupt_joint, histogram_counts())
    except CORE.AuditError:
        pass
    else:
        raise CORE.AuditError('joint phase conservation corruption accepted')
    print(json.dumps(dict(status='passed', synthetic_only=True, benchmark_executed=False,
                          formal_measurement_data_read=False,
                          checks=['raw snapshots', 'delta corruption rejection', 'counter regression',
                                  'parse failure', 'I/O failure', 'zero/unsigned/overflow', 'window ordering',
                                  'exact sampled histograms', 'joint corruption rejection',
                                  'CPU and wall boundary distinction']), sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--campaign', type=Path)
    parser.add_argument('--plan', type=Path, default=ROUND / 'scheduler-diagnostic/PLAN.json')
    parser.add_argument('--build-receipt', type=Path,
                        default=ROUND / 'scheduler-diagnostic/validation/BUILD_TEST_RECEIPT.json')
    parser.add_argument('--review', type=Path, default=HERE / 'SCHEDULER_STATIC_REVIEW.json')
    parser.add_argument('--binary', type=Path, help='Optional relocated exact ELF')
    parser.add_argument('--output', type=Path, help='New audit result file; never overwritten')
    parser.add_argument('--self-test', action='store_true')
    args = parser.parse_args()
    try:
        if args.self_test:
            require(not args.campaign and not args.output, 'self-test takes no measurement inputs or outputs')
            self_test()
            return
        require(args.campaign is not None, '--campaign is required')
        result, code = audit(args), 0
    except (CORE.AuditError, OSError, EOFError, KeyError, TypeError, ValueError, csv.Error) as error:
        result, code = dict(status='failed', independent=True, error=str(error), error_type=type(error).__name__), 1
    rendered = json.dumps(result, indent=2, sort_keys=True) + '\n'
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open('x') as handle:
            handle.write(rendered)
    sys.stdout.write(rendered)
    raise SystemExit(code)


if __name__ == '__main__':
    main()
