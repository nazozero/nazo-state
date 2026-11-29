#!/usr/bin/env python3
"""Independently audit the frozen 34-process callback diagnostic, never run it.

The numeric core is separately authored and hash-bound. Only a shallow view with
the diagnostic marker removed is passed to its ordinary operation/oracle checks;
the original bytes and all diagnostic distributions are checked separately.
"""
import argparse
from collections import Counter
from datetime import datetime, timezone
import fcntl
import gzip
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
CORE_SHA = 'd282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f'
PLAN_SHA = 'c0d76aead5ecc0a45300093e204bc58deac616d2069932a104c4060c35755e7d'
ELF_SHA = '98f9460077298fed33fa328c640675da7457cd235be3b1a9840e971af215c6c1'
RUNNER_SHA = 'a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa'
if hashlib.sha256((HERE / 'audit_campaign.py').read_bytes()).hexdigest() != CORE_SHA:
    raise RuntimeError('frozen independent numeric core changed')
SPEC = importlib.util.spec_from_file_location('independent_numeric_core', HERE / 'audit_campaign.py')
CORE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CORE)
require, digest, load = CORE.require, CORE.digest, CORE.read_json
FIELDS = ('pre_callback_ns', 'callback_ns', 'post_callback_ns', 'operation_wall_ns', 'operation_cpu_ns')
JOINT = ('pre_ns', 'callback_ns', 'post_ns', 'wall_ns', 'cpu_ns')


def timestamp(value):
    result = datetime.fromisoformat(value)
    require(result.tzinfo is not None and result.utcoffset().total_seconds() == 0, 'timestamp is not explicit UTC')
    return result


def check_phases(job, phases, counts):
    require(phases['timing_admissible'] is False and 'systematic rather than random' in phases['sampling'],
            'diagnostic admission/sampling label differs')
    threads, per, percent = map(int, (job['args'][4], job['args'][5], job['args'][6]))
    reads = sum((op * 37 + thread * 17) % 100 < percent
                for thread in range(threads) for op in range(0, per, 1024))
    total = threads * len(range(0, per, 1024))
    output = {}
    for role, samples in (('read', reads), ('write', total - reads)):
        observed = phases[role]
        missing = samples if job['args'][0] == 'bytes' and role == 'write' else 0
        require(observed['samples'] == samples and observed['missing_callback_samples'] == missing,
                role + ': callback coverage or systematic sample count differs')
        summaries, weighted = {}, {}
        for field in FIELDS:
            n = samples - missing if field in FIELDS[:3] else samples
            summaries[field] = CORE.check_histogram(observed[field], n, role + '.' + field, counts)
            require(observed[field].get('p999_ns') is None, 'small diagnostic sample must not admit P99.9')
            weighted[field] = sum(value * frequency for value, frequency in observed[field]['histogram'])
        if not missing:
            require(sum(weighted[field] for field in FIELDS[:3]) == weighted['operation_wall_ns'],
                    role + ': all-sample stage/wall conservation differs')
        joints = observed['slowest_joint_samples']
        require(len(joints) == min(64, samples), role + ': retained top64 count differs')
        top = []
        for value, frequency in reversed(observed['operation_wall_ns']['histogram']):
            top.extend([value] * min(frequency, 64 - len(top)))
            if len(top) == 64:
                break
        require([j['wall_ns'] for j in joints] == top, role + ': retained wall ranks differ')
        for joint in joints:
            require(set(joint) == set(JOINT), role + ': joint schema differs')
            for field in JOINT[3:]:
                CORE.integer(joint[field], role + '.' + field)
            if missing:
                require(all(joint[f] is None for f in JOINT[:3]), 'byte SET callback must be unavailable')
            else:
                for field in JOINT[:3]:
                    CORE.integer(joint[field], role + '.' + field)
                require(sum(joint[f] for f in JOINT[:3]) == joint['wall_ns'], 'joint stages do not conserve wall')
                counts['joint_stage_checks'] += 1
        for field, key in zip(FIELDS, JOINT):
            available = dict(observed[field]['histogram'])
            used = Counter(j[key] for j in joints if j[key] is not None)
            require(all(n <= available.get(v, 0) for v, n in used.items()), 'joint values exceed marginal frequency')
        joint_sums = {f: (None if missing and f in JOINT[:3] else sum(j[f] for j in joints)) for f in JOINT}
        joint_wall = joint_sums['wall_ns']
        output[role] = dict(samples=samples, missing_callbacks=missing, distributions=summaries,
                            all_sample_sum_ns={f: None if missing and f in FIELDS[:3] else weighted[f] for f in FIELDS},
                            top_joint_count=len(joints), top_joint_sum_ns=joint_sums,
                            top_joint_stage_wall_fractions={f: joint_sums[f] / joint_wall
                              if joint_wall and joint_sums[f] is not None else None for f in JOINT[:3]},
                            slowest_actual_joint=joints[0] if joints else None,
                            scope='Top64 weights describe these observed joint samples only; no population-tail or off-CPU decomposition.')
        counts['sampled_operations'] += samples
    return output


def audit(args):
    root, folder = args.root.resolve(), args.campaign.resolve()
    plan, build = load(args.plan), load(args.build_receipt)
    manifest, receipt, ledger = (load(folder / name) for name in ('manifest.json', 'receipt.json', 'attempt-ledger.json'))
    require(digest(args.plan) == PLAN_SHA and plan['total_processes'] == len(plan['jobs']) == 34, 'frozen diagnostic plan differs')
    require([j['id'] for j in plan['jobs']] == [f'd{i:02}' for i in range(34)], 'diagnostic order/identities differ')
    require(build['features'] == ['phases'] and build['rustc'].startswith('rustc 1.100.0 '), 'compiler/features differ')
    require(build['source_unchanged'] is True and build['binary_sha256'] == ELF_SHA, 'original phases build differs')
    sources = build['source_sha256']
    require(len(sources) == 15 and manifest['source_sha256'] == sources, 'source set differs')
    for name, wanted in sources.items():
        require(digest(root / name) == wanted, 'source differs: ' + name)
    require(manifest['source_commit'] == build['source_commit'] == plan['source_commit'], 'source identity differs')
    require(manifest['plan'] == plan and manifest['plan_sha256'] == receipt['plan_sha256'] == PLAN_SHA, 'plan binding differs')
    require(manifest['build_receipt_sha256'] == receipt['build_receipt_sha256'] == digest(args.build_receipt), 'build receipt differs')
    require(manifest['binary_sha256'] == receipt['binary_sha256'] == ELF_SHA, 'ELF binding differs')
    require(manifest['runner_sha256'] == digest(root / 'research/33-full-engine-round8/scripts/run_locked_plan.py') == RUNNER_SHA,
            'frozen locked runner differs')
    require(manifest['diagnostic'] is True and receipt['diagnostic'] is True, 'diagnostic marker absent')
    require(manifest['lock_path'] == '/tmp/nazo-state-round5-timing.lock' and manifest['controller_affinity'] == [0], 'coordination differs')
    require(manifest['protocol'] == receipt['protocol'] == 'full subprocess under common advisory flock; not physical exclusivity',
            'coordination disclosure differs')
    child_mask = manifest['child_initial_affinity']
    require(child_mask == sorted(set(child_mask)) and set(range(9)) <= set(child_mask), 'child mask differs')
    require(digest(folder / 'attempt-ledger.json') == receipt['ledger_sha256'], 'ledger hash differs')
    require([e['id'] for e in ledger] == [j['id'] for j in plan['jobs']], 'missing/extra/reordered attempt')
    require({p.name for p in (folder / 'records').iterdir()} == {f'{j["id"]}.json.gz' for j in plan['jobs']}, 'record file set differs')
    archive = folder / 'runs.jsonl.gz'
    require(digest(archive) == receipt['archive_sha256'], 'canonical archive hash differs')
    counts = dict(histograms=0, histogram_bins=0, latency_observations=0, percentile_checks=0,
                  p999_roles_admitted=0, arithmetic_formula_checks=0, csv_cells=0, csv_numeric_cells=0,
                  csv_null_cells=0, minimum_phase_ns=1 << 64, maximum_start_lag_fraction=0.0,
                  maximum_finish_spread_fraction=0.0, process_minus_worker_cpu_ns=[], joint_stage_checks=0,
                  sampled_operations=0)
    raw, expected, observations = hashlib.sha256(), [], []
    operations, active, waits, previous, lock_identity = 0, 0.0, 0.0, None, None
    with gzip.open(archive, 'rb') as stream:
        for index, line in enumerate(stream):
            require(index < 34 and line.endswith(b'\n'), 'extra/incomplete record')
            job, entry = plan['jobs'][index], ledger[index]
            require(entry['status'] == 'recorded' and entry['result_ok'] is True and entry['protocol_ok'] is True, 'unsuccessful attempt')
            require(entry['record_path'] == f'records/{job["id"]}.json.gz', 'record path differs')
            payload = (folder / entry['record_path']).read_bytes()
            require(hashlib.sha256(payload).hexdigest() == entry['record_sha256'] and gzip.decompress(payload) == line, 'immutable record differs')
            require(hashlib.sha256(line).hexdigest() == entry['raw_line_sha256'], 'raw line hash differs')
            raw.update(line)
            record = json.loads(line)
            require(record['job'] == job and record['command'] == [str(Path(build['binary']).resolve()), *job['args']], 'frozen command differs')
            require(record.get('exit_code') == 0 and 'error' not in record and 'protocol_error' not in record, 'failed diagnostic')
            require(record['protocol'] == 'cooperative-flock-full-subprocess' and record['lock_path_stable_after_child'] is True, 'lock observation differs')
            identity = (entry['lock_dev'], entry['lock_inode'])
            lock_identity = identity if lock_identity is None else lock_identity
            require(identity == lock_identity and entry['lock_inode_after'] == entry['lock_inode'], 'lock identity changed')
            times = [timestamp(entry['lock_wait_started_utc']), timestamp(entry['lock_acquired_utc']),
                     timestamp(record['process_started_utc']), timestamp(record['process_exited_utc']),
                     timestamp(entry['lock_release_boundary_utc'])]
            require(times == sorted(times) and (previous is None or previous <= times[0]), 'attempt timing/order differs')
            require(entry['process_exited_utc'] == record['process_exited_utc'], 'exit observation differs')
            previous = times[-1]
            for number in (record['runner_wall_seconds'], entry['lock_wait_seconds']):
                require(type(number) in (int, float) and math.isfinite(number) and number >= 0, 'invalid interval')
            active += record['runner_wall_seconds']
            waits += entry['lock_wait_seconds']
            require(hashlib.sha256(record['stdout'].encode()).hexdigest() == record['stdout_sha256'] == entry['stdout_sha256'], 'stdout identity differs')
            row = json.loads(record['stdout'])
            require(row['allowed_cpus'] == child_mask and row['phases'] is not None, 'affinity/phase data differs')
            ordinary_view = dict(row, phases=None)
            expected.append(CORE.check_row(job, ordinary_view, counts))
            phases = check_phases(job, row['phases'], counts)
            operations += row['operations']
            observations.append(dict(id=job['id'], case=job['case'], backend=job['backend'], operations=row['operations'],
                                     phase_ns=row['phase_ns'], phase_cpu_ns=row['phase_cpu_ns'],
                                     worker_cpu_ns=sum(w['cpu_ns'] for w in row['workers']),
                                     voluntary_switches=sum(w['voluntary_switches'] for w in row['workers']),
                                     involuntary_switches=sum(w['involuntary_switches'] for w in row['workers']), roles=phases))
    require(len(observations) == 34 and operations == 91_600_000 == receipt['total_completed_operations'], 'diagnostic work incomplete')
    require(receipt['expected'] == receipt['completed'] == 34 and receipt['completed_ids'] == [j['id'] for j in plan['jobs']] and
            receipt['failures'] == [] and receipt['source_changed'] == [], 'receipt accounting differs')
    for name in ('complete', 'source_unchanged', 'binary_unchanged', 'plan_unchanged', 'build_receipt_unchanged'):
        require(receipt[name] is True, 'failed final flag: ' + name)
    require(raw.hexdigest() == receipt['raw_sha256'], 'raw stream differs')
    CORE.near(receipt['active_seconds'], active, 'active interval sum')
    require(receipt['wall_seconds'] >= active + waits, 'controller interval omits waits')
    require(digest(folder / 'summary.csv') == receipt['summary_sha256'], 'CSV identity differs')
    CORE.check_csv(folder / 'summary.csv', expected, counts)
    binary = args.binary or Path(build['binary'])
    require(digest(binary) == ELF_SHA, 'actual diagnostic ELF differs')
    gaps = counts.pop('process_minus_worker_cpu_ns')
    counts.update(minimum_process_minus_worker_cpu_ns=min(gaps), maximum_process_minus_worker_cpu_ns=max(gaps))
    return dict(status='passed', independent=True, imported_runner_or_harness=False, diagnostic_only=True,
                audited_at_utc=datetime.now(timezone.utc).isoformat(), archived_processes=34,
                total_completed_operations=operations, metrics=counts, observations=observations,
                plan_sha256=PLAN_SHA, binary_sha256=ELF_SHA, runner_sha256=RUNNER_SHA,
                numeric_core_sha256=CORE_SHA, audit_source_sha256=digest(__file__),
                campaign_receipt_sha256=digest(folder / 'receipt.json'), raw_sha256=raw.hexdigest(),
                archive_sha256=receipt['archive_sha256'], ledger_sha256=receipt['ledger_sha256'],
                summary_sha256=receipt['summary_sha256'], build_receipt_sha256=digest(args.build_receipt),
                source_sha256=sources, lock_dev=lock_identity[0], lock_inode=lock_identity[1],
                limitations=['Systematic sampling can alias deterministic role/key traces.',
                             'Sampled P99 is diagnostic; no sampled role has 100k observations for admitted P99.9.',
                             'Pre-callback includes hash/admission/lookup, post includes publish/unlock/Drop; neither isolates lock wait.',
                             'CPU and wall sampling intervals differ and include clock overhead; subtraction is not exact blocked time.',
                             'Top64 has no worker/op identifier and cannot be joined to scheduler snapshots.',
                             'Common advisory lock is not physical-host exclusivity or PMU/coherence evidence.'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--campaign', type=Path, required=True)
    parser.add_argument('--plan', type=Path, default=HERE.parent / 'DIAGNOSTIC_PLAN.json')
    parser.add_argument('--build-receipt', type=Path, default=HERE / 'BUILD_phases.json')
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    require(not args.output.exists(), 'audit output already exists')
    os.sched_setaffinity(0, {0})
    with open('/tmp/nazo-state-round5-timing.lock', 'a+b') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            result, code = audit(args), 0
        except (CORE.AuditError, OSError, EOFError, KeyError, TypeError, ValueError) as error:
            result, code = dict(status='failed', independent=True, error=str(error), error_type=type(error).__name__), 1
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    print(json.dumps({k: v for k, v in result.items() if k not in ('observations', 'source_sha256')}))
    raise SystemExit(code)


if __name__ == '__main__':
    main()
