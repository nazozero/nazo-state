#!/usr/bin/env python3
"""Independent C2 numeric/source/ledger audit; no runner import or benchmark run.

Run after the campaign, under the common timing flock and pinned to CPU 0.
This checks the actual isolated C2 engine/harness, not the original C1 sources.
"""
import argparse
import csv
from datetime import datetime, timezone
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
NUMERIC_CORE_SHA = 'd282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f'
if hashlib.sha256((HERE / 'audit_campaign.py').read_bytes()).hexdigest() != NUMERIC_CORE_SHA:
    raise RuntimeError('independent numeric audit core changed after review')
SPEC = importlib.util.spec_from_file_location('independent_numeric_core', HERE / 'audit_campaign.py')
CORE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CORE)
require = CORE.require
digest = CORE.digest
load = CORE.read_json
PLAN_SHA = '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'
RUNNER_SHA = 'a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa'
BUILD_BINDING_SHA = '771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c'
C2 = Path('research/33-full-engine-round8/unlock-order')
REQUIRED = ('engine/Cargo.toml', 'engine/Cargo.lock', 'engine/src/lib.rs',
            'engine/src/store.rs', 'engine/src/commit.rs', 'engine/src/journal.rs',
            'engine/src/durable.rs', 'harness/Cargo.toml', 'harness/Cargo.lock',
            'harness/rust-toolchain.toml', 'harness/src/main.rs',
            'harness/src/baseline.rs', 'harness/src/retirement.rs', 'harness/src/phases.rs')


def utc_time(value):
    parsed = datetime.fromisoformat(value)
    require(parsed.tzinfo is not None and parsed.utcoffset().total_seconds() == 0,
            'ledger timestamp is not explicit UTC')
    return parsed


def finite_nonnegative(value, label):
    require(type(value) in (int, float) and math.isfinite(value) and value >= 0,
            label + ': invalid nonnegative duration')
    return value


def check_build_binding(root, path):
    """Preserve the actual precommit build history behind the flat controller view."""
    require(digest(path) == BUILD_BINDING_SHA, 'not the reviewed existing-ELF binding')
    binding = load(path)
    require(binding['kind'] == 'existing_c2_binary_binding' and binding['not_a_build'] is True,
            'flat binding must not masquerade as a new build')
    require('post-build byte-equality' in binding['source_commit_role'], 'post-build commit role is undisclosed')
    references = {}
    for key in ('original_build_receipt', 'historical_raw_receipt', 'commit_binding_receipt'):
        ref = binding[key]
        require(digest(root / ref['path']) == ref['sha256'], 'changed historical reference: ' + key)
        references[key] = load(root / ref['path'])
    author, raw, commit = (references[k] for k in
                           ('original_build_receipt', 'historical_raw_receipt', 'commit_binding_receipt'))
    merged = {}
    for group in ('normal_compiled_rust_inputs_sha256', 'normal_configuration_inputs_sha256',
                  'all_features_engine_test_inputs_sha256', 'prepared_additional_inputs_sha256'):
        for name, wanted in author[group].items():
            require(name not in merged or merged[name] == wanted, 'contradictory author source groups')
            merged[name] = wanted
    merged[author['plan']['repo_relative_path']] = author['plan']['sha256']
    require(merged == binding['source_sha256'] and len(merged) == 22, 'flat source mapping differs from author build')
    for name, wanted in merged.items():
        relative = Path(name).relative_to(C2).as_posix()
        require(raw['source_sha256'][relative] == wanted, 'initial admission source differs: ' + name)
        require(digest(root / name) == wanted, 'current admitted source differs: ' + name)
    matches = {m['repo_relative_path']: m for m in commit['matches']}
    require(set(matches) == set(merged) and commit['all_equal'] is True, 'commit binding coverage differs')
    for name, wanted in merged.items():
        m = matches[name]
        require(m['equal'] is True and m['compiled_or_admitted_sha256'] == m['checkpoint_blob_sha256'] == wanted,
                'recorded checkpoint/source byte binding differs: ' + name)
    require(binding['source_commit'] == commit['checkpoint_commit'], 'post-build checkpoint differs')
    require(commit['build_receipt_sha256'] == binding['original_build_receipt']['sha256'] and
            commit['historical_build_receipt_unchanged_sha256'] == binding['historical_raw_receipt']['sha256'],
            'commit binding rewrites historical receipts')
    require(binding['binary'] == author['binary']['absolute_build_output'] == raw['binary'], 'existing ELF path differs')
    require(binding['binary_sha256'] == author['binary']['sha256'] == raw['binary_sha256'] == commit['binary_sha256'],
            'existing ELF identity differs')
    require(binding['features'] == author['binary']['features'] == raw['features_normal'] == [], 'normal features differ')
    require(binding['rustc'] == author['rustc'] == raw['rustc'] and binding['command'] == author['command'],
            'binding changes actual build command/compiler')
    require(binding['plan_sha256'] == author['plan']['sha256'] == raw['plan_sha256'] == commit['plan_sha256'] == PLAN_SHA,
            'historical plan binding differs')
    return binding, dict(kind=binding['kind'], not_a_build=True, source_commit=binding['source_commit'],
                         source_commit_role=binding['source_commit_role'], initial_final_current_sources=22,
                         original_build_sha256=binding['original_build_receipt']['sha256'],
                         historical_raw_receipt_sha256=binding['historical_raw_receipt']['sha256'],
                         commit_binding_sha256=binding['commit_binding_receipt']['sha256'])


def audit(args):
    root, folder = args.root.resolve(), args.campaign.resolve()
    plan = load(args.plan)
    build, provenance = check_build_binding(root, args.build_receipt)
    manifest, receipt = load(folder / 'manifest.json'), load(folder / 'receipt.json')
    ledger = load(folder / 'attempt-ledger.json')
    require(digest(args.plan) == PLAN_SHA, 'not the frozen C2 plan')
    require((plan['total_processes'], plan['case_count'], plan['repeat_count']) == (144, 8, 3),
            'C2 must retain the complete 144-process, 8-case, 3-repeat panel')
    require(all(c['backends'] == ['baseline', 'retirement', 'candidate'] for c in plan['cases']),
            'C2 three-control meanings/order changed')
    planned_ops = CORE.check_plan(plan)
    require(manifest['plan'] == plan and manifest['plan_sha256'] == build['plan_sha256'] == PLAN_SHA,
            'plan/build/manifest identities differ')
    require(manifest['build_receipt_sha256'] == digest(args.build_receipt), 'build identity differs')
    require(manifest['binary_sha256'] == build['binary_sha256'], 'ELF identity differs')
    require(manifest['source_commit'] == build['source_commit'], 'source commit differs')
    require(build['features'] == [] and build['rustc'].startswith(plan['compiler']),
            'C2 must use the frozen compiler without census/phases features')
    require(build.get('source_unchanged') is True, 'build did not establish unchanged source')
    require('--release' in build['command'] and '--features' not in build['command'] and
            '--all-features' not in build['command'], 'unexpected build feature/profile command')
    sources = build['source_sha256']
    require(manifest['source_sha256'] == sources, 'manifest/build source sets differ')
    resolved = {}
    for name, wanted in sources.items():
        path = Path(name)
        path = path if path.is_absolute() else root / path
        require(digest(path) == wanted, 'frozen build source differs: ' + name)
        resolved[path.resolve()] = wanted
    required = {(root / C2 / name).resolve() for name in REQUIRED}
    require(required <= set(resolved), 'build receipt omits actual isolated C2 source/dependency files')
    for name, wanted in plan['source_sha256'].items():
        require(resolved.get((root / name).resolve()) == wanted, 'C2 plan/source binding differs: ' + name)
    require(resolved[(root / C2 / 'harness/src/baseline.rs').resolve()] ==
            '6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9', 'F7 baseline changed')
    require(resolved[(root / C2 / 'harness/src/retirement.rs').resolve()] ==
            'df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b', 'C1 retirement control changed')
    runner = root / 'research/33-full-engine-round8/scripts/run_locked_plan.py'
    require(digest(runner) == manifest['runner_sha256'] == RUNNER_SHA, 'reviewed controller differs')
    require(manifest['diagnostic'] is False and receipt['diagnostic'] is False, 'diagnostic observations in C2')
    require(manifest['lock_path'] == plan['shared_timing_lock'] == '/tmp/nazo-state-round5-timing.lock',
            'common lock pathname differs')
    require(manifest['controller_affinity'] == [0] and manifest['coordinator_cpu'] == 0,
            'controller affinity not fixed to CPU 0')
    child_mask = manifest['child_initial_affinity']
    require(child_mask == sorted(set(child_mask)) and set(range(9)) <= set(child_mask),
            'child initial affinity cannot provide CPUs 0..8')
    require(manifest['protocol'] == receipt['protocol'] ==
            'full subprocess under common advisory flock; not physical exclusivity', 'protocol disclosure differs')
    require(digest(folder / 'attempt-ledger.json') == receipt['ledger_sha256'], 'ledger SHA differs')
    require(isinstance(ledger, list) and [e['id'] for e in ledger] == [j['id'] for j in plan['jobs']],
            'ledger has gaps, duplicates or reordered jobs')

    counts = dict(histograms=0, histogram_bins=0, latency_observations=0, percentile_checks=0,
                  p999_roles_admitted=0, arithmetic_formula_checks=0, csv_cells=0, csv_numeric_cells=0,
                  csv_null_cells=0, minimum_phase_ns=1 << 64, maximum_start_lag_fraction=0.0,
                  maximum_finish_spread_fraction=0.0, process_minus_worker_cpu_ns=[])
    expected_rows, successful = [], []
    raw_hash, per_job_hash = hashlib.sha256(), hashlib.sha256()
    total_ops, active_seconds, lock_wait_seconds = 0, 0.0, 0.0
    previous_release, inode_identity = None, None
    archive = folder / 'runs.jsonl.gz'
    require(digest(archive) == receipt['archive_sha256'], 'canonical gzip SHA differs')
    expected_record_files = {f"{job['id']}.json.gz" for job in plan['jobs']}
    require({p.name for p in (folder / 'records').iterdir()} == expected_record_files,
            'immutable record directory has missing or extra files')
    with gzip.open(archive, 'rb') as stream:
        for index, line in enumerate(stream):
            require(index < len(plan['jobs']) and line.endswith(b'\n'), 'extra/incomplete canonical record')
            job, entry = plan['jobs'][index], ledger[index]
            require(entry['status'] == 'recorded' and entry['result_ok'] is True and entry['protocol_ok'] is True,
                    'C2 contains an unrecorded, failed, unlaunched or protocol-invalid attempt')
            wanted_path = f"records/{job['id']}.json.gz"
            require(entry['record_path'] == wanted_path, 'record path is not the unique planned job file')
            payload = (folder / wanted_path).read_bytes()
            require(hashlib.sha256(payload).hexdigest() == entry['record_sha256'], 'per-job gzip SHA differs')
            job_line = gzip.decompress(payload)
            require(job_line == line, 'canonical row differs byte-for-byte from its immutable job record')
            line_sha = hashlib.sha256(line).hexdigest()
            require(line_sha == entry['raw_line_sha256'], 'ledger raw-line SHA differs')
            raw_hash.update(line)
            per_job_hash.update(job_line)
            record = json.loads(line)
            require(record['job'] == job and record['command'] == [str(Path(build['binary']).resolve()), *job['args']],
                    'record job/argv/ELF path differs from the frozen plan')
            require(record.get('exit_code') == 0 and 'error' not in record and 'protocol_error' not in record,
                    'failed result in complete C2 panel')
            require(record['protocol'] == 'cooperative-flock-full-subprocess' and
                    record['lock_path_stable_after_child'] is True, 'missing full-process lock validation')
            require(entry['lock_inode_after'] == entry['lock_inode'], 'lock inode changed across subprocess')
            identity = (entry['lock_dev'], entry['lock_inode'])
            if inode_identity is None:
                inode_identity = identity
            require(identity == inode_identity, 'lock identity changed within the panel')
            times = [utc_time(entry['lock_wait_started_utc']), utc_time(entry['lock_acquired_utc']),
                     utc_time(record['process_started_utc']), utc_time(record['process_exited_utc']),
                     utc_time(entry['lock_release_boundary_utc'])]
            require(times == sorted(times), 'lock/process observation timestamps are reversed')
            require(entry['process_exited_utc'] == record['process_exited_utc'], 'exit observation differs')
            if previous_release is not None:
                require(previous_release <= times[0], 'sequential attempt observations overlap')
            previous_release = times[-1]
            lock_wait_seconds += finite_nonnegative(entry['lock_wait_seconds'], 'lock wait')
            active_seconds += finite_nonnegative(record['runner_wall_seconds'], 'active process interval')
            stdout = record['stdout']
            require(isinstance(stdout, str) and hashlib.sha256(stdout.encode()).hexdigest() ==
                    record['stdout_sha256'] == entry['stdout_sha256'], 'stdout hash identity differs')
            row = json.loads(stdout)
            require(row['allowed_cpus'] == child_mask, 'child inherited the wrong affinity mask')
            wanted = CORE.check_row(job, row, counts)
            expected_rows.append(wanted)
            successful.append(job['id'])
            total_ops += wanted['operations']
    require(len(successful) == len(plan['jobs']) == 144, 'C2 omitted planned observations')
    require(raw_hash.hexdigest() == per_job_hash.hexdigest() == receipt['raw_sha256'], 'raw stream SHA differs')
    require(receipt['expected'] == 144 and receipt['completed'] == 144 and
            receipt['completed_ids'] == successful and receipt['failures'] == [], 'receipt completion differs')
    require(total_ops == planned_ops == receipt['total_completed_operations'], 'operation sum differs')
    for key in ('complete', 'source_unchanged', 'binary_unchanged', 'plan_unchanged', 'build_receipt_unchanged'):
        require(receipt[key] is True, 'failed final immutability/completion flag: ' + key)
    require(receipt['source_changed'] == [], 'changed source list is nonempty')
    require(receipt['plan_sha256'] == PLAN_SHA and receipt['build_receipt_sha256'] == digest(args.build_receipt),
            'receipt plan/build identity differs')
    CORE.near(receipt['active_seconds'], active_seconds, 'active interval sum')
    require(receipt['wall_seconds'] >= active_seconds + lock_wait_seconds, 'wall interval omits lock waits')
    summary = folder / 'summary.csv'
    require(digest(summary) == receipt['summary_sha256'], 'CSV SHA differs')
    CORE.check_csv(summary, expected_rows, counts)
    elf = args.binary.resolve() if args.binary else Path(build['binary'])
    require(elf.is_file() and digest(elf) == build['binary_sha256'], 'actual C2 ELF bytes absent or different')
    gaps = counts.pop('process_minus_worker_cpu_ns')
    counts.update(minimum_process_minus_worker_cpu_ns=min(gaps), maximum_process_minus_worker_cpu_ns=max(gaps))
    return dict(status='passed', independent=True, imported_runner_or_harness=False,
                audited_at_utc=datetime.now(timezone.utc).isoformat(), archived_processes=144,
                actual_isolated_c2_dependency_checks=len(required), source_sha256_checks=len(sources),
                total_completed_operations=total_ops, metrics=counts,
                protocol=dict(full_process_advisory_lock_records=144, lock_dev=inode_identity[0],
                              lock_inode=inode_identity[1], lock_wait_seconds=lock_wait_seconds,
                              controller_affinity=[0], child_initial_affinity=child_mask,
                              physical_exclusivity_established=False),
                plan_sha256=PLAN_SHA, build_receipt_sha256=digest(args.build_receipt),
                build_provenance=provenance,
                runner_sha256=RUNNER_SHA, audit_source_sha256=digest(Path(__file__)),
                numeric_core_sha256=NUMERIC_CORE_SHA,
                campaign_receipt_sha256=digest(folder / 'receipt.json'),
                archive_sha256=receipt['archive_sha256'], raw_sha256=receipt['raw_sha256'],
                ledger_sha256=receipt['ledger_sha256'], summary_sha256=receipt['summary_sha256'],
                binary_sha256=build['binary_sha256'], binary_path=str(elf), source_sha256=sources,
                limitations=['Recomputes archived metrics and source identity, not linearizability histories.',
                             'Advisory coordination is not physical host exclusivity, PMU or coherence evidence.',
                             'UTC process-exit observations include controller validation before record commit.',
                             'Closed-loop exact service-time ranks do not establish an offered-load SLO.',
                             'Uniform adjacent shard pairs are not arbitrary partially overlapping transactions.'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=HERE.parents[2])
    parser.add_argument('--campaign', type=Path, required=True)
    parser.add_argument('--plan', type=Path, default=HERE.parent / 'unlock-order/PLAN.json')
    parser.add_argument('--build-receipt', type=Path,
                        default=HERE.parent / 'unlock-order/validation/BUILD_NORMAL_BINDING.json')
    parser.add_argument('--binary', type=Path, help='Relocated copy of the exact recorded C2 ELF')
    parser.add_argument('--output', type=Path, help='New audit result file; never overwritten')
    args = parser.parse_args()
    try:
        result, code = audit(args), 0
    except (CORE.AuditError, OSError, EOFError, KeyError, TypeError, ValueError, csv.Error) as error:
        result, code = dict(status='failed', independent=True, imported_runner_or_harness=False,
                            error=str(error), error_type=type(error).__name__), 1
    rendered = json.dumps(result, indent=2, sort_keys=True) + '\n'
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open('x') as output:
            output.write(rendered)
    sys.stdout.write(rendered)
    raise SystemExit(code)


if __name__ == '__main__':
    main()
