#!/usr/bin/env python3
"""Independent archive audit. Never imports the runner or runs a benchmark."""
import argparse
import collections
import csv
import datetime
import gzip
import hashlib
import json
import math
from pathlib import Path
import sys


class AuditError(Exception):
    pass


def require(ok, why):
    if not ok:
        raise AuditError(why)


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def read_json(path):
    return json.loads(Path(path).read_text(encoding='utf-8'))


def integer(value, name, minimum=0):
    require(type(value) is int and value >= minimum, f'{name}: invalid integer {value!r}')
    return value


def near(actual, wanted, name):
    require(isinstance(actual, (float, int)) and not isinstance(actual, bool), f'{name}: not numeric')
    require(math.isfinite(actual) and math.isclose(actual, wanted, rel_tol=1e-12, abs_tol=1e-9),
            f'{name}: got {actual!r}, independently expected {wanted!r}')


def check_plan(plan):
    cases = {c['name']: c for c in plan['cases']}
    require(len(cases) == len(plan['cases']) == plan['case_count'], 'case names/count differ')
    jobs = plan['jobs']
    require(len(jobs) == plan['total_processes'], 'job/process count differs')
    require([j['id'] for j in jobs] == [f'{i:03}' for i in range(len(jobs))], 'job IDs missing/duplicated')
    wanted = collections.Counter((c['name'], b, p, r) for c in plan['cases']
                                 for b in c['backends'] for p in ('throughput', 'latency')
                                 for r in range(plan['repeat_count']))
    actual = collections.Counter()
    operations = 0
    for job in jobs:
        c = cases[job['case']]
        actual[job['case'], job['backend'], job['phase'], job['repeat']] += 1
        argv = [c['mode'], job['backend'], c['operation'], c['pattern'], str(c['threads']),
                str(c['ops']), str(c['read_percent']), str(c['bytes']), job['phase'],
                str(c['keys']), str(c['shards']), c['payload']]
        require(job['args'] == argv, f"job {job['id']}: case/argv mismatch")
        require(c['ops'] > 0 and c['ops'] % 100 == 0 and 0 <= c['read_percent'] <= 100,
                'invalid fixed-ratio work count')
        operations += c['threads'] * c['ops']
    require(actual == wanted, 'jobs are not the exact case/backend/pass/repeat product')
    require(operations == plan['total_operations'], 'planned operation sum differs')
    return operations


def check_histogram(dist, wanted_samples, role, counts):
    """Recover nearest ranks using cumulative exact-bin counts, not author code."""
    samples = integer(dist['samples'], role + '.samples')
    require(samples == wanted_samples, role + ': sample count differs from role completions')
    bins = dist['histogram']
    require(isinstance(bins, list), role + ': histogram not a list')
    total, previous = 0, -1
    for item in bins:
        require(isinstance(item, list) and len(item) == 2, role + ': malformed bin')
        latency = integer(item[0], role + '.latency')
        frequency = integer(item[1], role + '.frequency', 1)
        require(latency > previous, role + ': bins duplicated or unsorted')
        previous, total = latency, total + frequency
    require(total == samples, role + ': exact-bin sum differs')
    counts['histograms'] += 1
    counts['histogram_bins'] += len(bins)
    counts['latency_observations'] += samples
    summary_names = ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns')
    summary = {name: None for name in summary_names}
    summary['samples'] = samples
    if not samples:
        require(not bins, role + ': nonempty zero-sample histogram')
        for name in (*summary_names, 'empirical_p999_ns'):
            require(dist.get(name) is None, role + ': empty role has percentile')
        return summary
    fractions = {'p50_ns': (1, 2), 'p95_ns': (95, 100), 'p99_ns': (99, 100),
                 'empirical_p999_ns': (999, 1000), 'max_ns': (1, 1)}
    ranks = {k: (samples * n + d - 1) // d for k, (n, d) in fractions.items()}
    values, cumulative = {}, 0
    for latency, frequency in bins:
        cumulative += frequency
        for name, rank in ranks.items():
            if name not in values and cumulative >= rank:
                values[name] = latency
    require(set(values) == set(ranks), role + ': missing nearest rank')
    for name, value in values.items():
        require(dist.get(name) == value, role + '.' + name + ': incorrect nearest rank')
        counts['percentile_checks'] += 1
    admitted = samples >= 100_000
    p999 = values['empirical_p999_ns'] if admitted else None
    require(dist.get('p999_minimum_100k') is admitted, role + ': wrong P99.9 admission flag')
    require(dist.get('p999_ns') == p999, role + ': wrong P99.9 value/admission')
    require(dist.get('quantile') == 'nearest-rank', role + ': incorrect quantile label')
    counts['percentile_checks'] += 1
    counts['p999_roles_admitted'] += int(admitted)
    for name in summary_names:
        summary[name] = p999 if name == 'p999_ns' else values[name]
    return summary


SCALARS = ('operations', 'completed_reads', 'completed_writes', 'phase_ns', 'phase_cpu_ns',
           'ops_per_s', 'phase_cpu_ns_per_op', 'setup_ns', 'prepare_ns', 'validation_ns',
           'drain_ns', 'drop_ns', 'full_lifecycle_ns', 'full_lifecycle_cpu_ns')
MEMORIES = ('memory_before', 'memory_ready', 'memory_before_drop', 'memory_after_drop')
MEMORY_FIELDS = ('hwm_kib', 'private_dirty_kib', 'pss_kib', 'rss_kib')


def check_row(job, row, counts):
    argv_names = ('mode', 'backend', 'operation', 'pattern', 'threads', 'operations_per_thread',
                  'read_percent', 'payload_bytes', 'pass', 'keys', 'shards', 'payload_kind')
    for name, argument in zip(argv_names, job['args']):
        require(str(row[name]) == argument, name + ': observed/frozen argv differ')
    threads, per, percent = map(int, (job['args'][4], job['args'][5], job['args'][6]))
    operations = threads * per
    # Recompute each role schedule over its full period, including thread phase.
    worker_reads = [sum((step * 37 + t * 17) % 100 < percent for step in range(100)) * (per // 100)
                    for t in range(threads)]
    reads, writes = sum(worker_reads), operations - sum(worker_reads)
    require((row['operations'], row['completed_reads'], row['completed_writes']) ==
            (operations, reads, writes), 'completed-operation/role counts differ')
    require(row['correct'] is True, 'engine final-state check failed')
    require(row['census'] is None and row['phases'] is None, 'instrumented output in normal campaign')
    require(row['coordinator_pin_ok'] is True, 'coordinator affinity failed')
    workers, allowed = row['workers'], row['allowed_cpus']
    require(len(workers) == threads and sorted(w['thread'] for w in workers) == list(range(threads)),
            'worker identities/count differ')
    require(len(allowed) == len(set(allowed)) and len(allowed) > threads, 'invalid allowed CPU list')
    for w in workers:
        t = w['thread']
        require(w['pin_ok'] is True and w['cpu'] == allowed[t + 1], f'worker {t}: affinity differs')
        require(w['reads'] == worker_reads[t] and w['writes'] == per - worker_reads[t],
                f'worker {t}: role counts differ')
        for name in ('cpu_ns', 'voluntary_switches', 'involuntary_switches', 'start_lag_ns', 'finish_ns'):
            integer(w[name], f'worker {t}.{name}')
        require(w['finish_ns'] >= w['start_lag_ns'], f'worker {t}: reversed wall interval')
        require(type(w['checksum']) is int and 0 <= w['checksum'] < (1 << 64), f'worker {t}: bad checksum type')
    require(sum(w['reads'] for w in workers) == reads and sum(w['writes'] for w in workers) == writes,
            'worker role totals differ')
    phase = integer(row['phase_ns'], 'phase_ns', 1)
    cpu = integer(row['phase_cpu_ns'], 'phase_cpu_ns')
    require(phase >= max(w['finish_ns'] for w in workers), 'phase ends before worker completion')
    for name in ('setup_ns', 'prepare_ns', 'validation_ns', 'drain_ns', 'drop_ns',
                 'full_lifecycle_ns', 'full_lifecycle_cpu_ns'):
        integer(row[name], name)
    require(row['full_lifecycle_ns'] >= phase and row['full_lifecycle_cpu_ns'] >= cpu,
            'lifecycle clock smaller than phase clock')
    rate, cpu_per = operations * 1_000_000_000.0 / phase, cpu / operations
    near(row['ops_per_s'], rate, 'throughput formula')
    near(row['phase_cpu_ns_per_op'], cpu_per, 'CPU per operation formula')
    counts['arithmetic_formula_checks'] += 2
    gap = cpu - sum(w['cpu_ns'] for w in workers)
    counts['process_minus_worker_cpu_ns'].append(gap)
    counts['minimum_phase_ns'] = min(counts['minimum_phase_ns'], phase)
    lag = max(w['start_lag_ns'] for w in workers)
    spread = max(w['finish_ns'] for w in workers) - min(w['finish_ns'] for w in workers)
    counts['maximum_start_lag_fraction'] = max(counts['maximum_start_lag_fraction'], lag / phase)
    counts['maximum_finish_spread_fraction'] = max(counts['maximum_finish_spread_fraction'], spread / phase)
    # Independent CSV construction. No runner flatten function is imported/called.
    expected = {'id': job['id'], 'case': job['case'], 'repeat': job['repeat'],
                'backend': job['backend'], 'phase': job['phase']}
    expected.update({name: row[name] for name in SCALARS})
    expected.update(operations=operations, completed_reads=reads, completed_writes=writes,
                    ops_per_s=rate, phase_cpu_ns_per_op=cpu_per)
    for role, completed in (('read', reads), ('write', writes)):
        samples = completed if job['phase'] == 'latency' else 0
        dist = check_histogram(row[role + '_latency'], samples, role, counts)
        expected.update({role + '_' + name: value for name, value in dist.items()})
    for phase_name in MEMORIES:
        require(set(row[phase_name]) == set(MEMORY_FIELDS), phase_name + ': memory fields missing/added')
        for name in MEMORY_FIELDS:
            value = row[phase_name][name]
            if value is not None:
                integer(value, phase_name + '.' + name)
            expected[phase_name + '_' + name] = value
    for name in ('cpu_ns', 'voluntary_switches', 'involuntary_switches'):
        expected['worker_' + name] = sum(w[name] for w in workers)
    expected.update(max_start_lag_ns=lag, finish_spread_ns=spread, correct=True)
    if job['backend'] == 'kevy':
        require('synchronous payload del drain' in row['cleanup_scope'] and
                'outlive Store drop' in row['cleanup_scope'], 'Kevy cleanup limit missing')
    else:
        require(row['cleanup_scope'].startswith('synchronous Store destruction'), 'native cleanup scope missing')
    return expected


def check_csv(path, expected, counts):
    with path.open(newline='', encoding='utf-8') as handle:
        reader = csv.DictReader(handle)
        require(reader.fieldnames is not None and len(reader.fieldnames) == len(set(reader.fieldnames)),
                'CSV header missing/duplicated')
        observed = list(reader)
    require(len(observed) == len(expected), 'CSV row count differs from successful archive records')
    for row, wanted in zip(observed, expected):
        require(set(row) == set(wanted), 'CSV columns missing/added')
        for name, value in wanted.items():
            actual = row[name]
            label = f"CSV job {wanted['id']} {name}"
            if value is None:
                require(actual == '', label + ': null must be empty')
                counts['csv_null_cells'] += 1
            elif type(value) is float:
                near(float(actual), value, label)
                counts['csv_numeric_cells'] += 1
            else:
                require(actual == str(value), label + ': value differs')
                counts['csv_numeric_cells'] += int(type(value) is int)
            counts['csv_cells'] += 1


def check_budget_extension(args, root, folder, plan, build, manifest, receipt):
    """Independently establish that a union preserves two untouched segments."""
    is_union = manifest.get('kind') == 'budget_extension_union'
    require(is_union == (receipt.get('kind') == 'budget_extension_union'), 'union manifest/receipt kinds differ')
    if not is_union:
        require(not receipt.get('execution_budget_extended', False), 'undeclared execution budget extension')
        return dict(execution_budget_extended=False, segment_count=1)
    require(receipt.get('execution_budget_extended') is True, 'union omits budget extension disclosure')

    def ref_file(reference):
        path = Path(reference['path'])
        path = path if path.is_absolute() else root / path
        require(digest(path) == reference['sha256'], 'extension reference differs: ' + str(path))
        return path

    extension_path = ref_file(manifest['runtime_extension'])
    extension = read_json(extension_path)
    kind = 'execution_budget_extension_existing_binary'
    require(extension['kind'] == kind and extension['not_a_rebuild'] is True and
            extension['scientific_configuration_unchanged'] is True and extension['no_attempted_job_reexecuted'] is True,
            'extension is not a declared budget-only reuse of the original executable')
    require(digest(ref_file(extension['original_plan'])) == digest(args.plan) and
            digest(ref_file(extension['original_build_receipt'])) == digest(args.build_receipt), 'extension origin differs')
    require(receipt['runtime_extension_sha256'] == digest(extension_path), 'union extension SHA differs')
    extra = integer(extension['additional_budget_seconds'], 'additional budget', 1)
    segments = manifest['segments']
    require(len(segments) == 2 and extension['original_segment'] == segments[0], 'extension original segment differs')
    require(receipt['segment_receipt_sha256'] == [s['receipt_sha256'] for s in segments], 'union segment receipt hashes differ')
    directories, segment_receipts, segment_manifests, csv_data = [], [], [], []
    combined_archive = hashlib.sha256()
    offset = 0
    for descriptor in segments:
        directory = Path(descriptor['directory'])
        directory = (directory if directory.is_absolute() else root / directory).resolve()
        require(directory != folder and directory not in directories, 'union/segment paths overlap')
        directories.append(directory)
        sr, sm = read_json(directory / 'receipt.json'), read_json(directory / 'manifest.json')
        require(sr == descriptor['receipt'] and digest(directory / 'receipt.json') == descriptor['receipt_sha256'] and
                digest(directory / 'manifest.json') == descriptor['manifest_sha256'], 'segment receipt/manifest changed')
        require(sr['source_changed'] == [] and sr['binary_unchanged'] is True, 'segment executable or source changed')
        for filename, field in (('runs.jsonl.gz', 'archive_sha256'), ('summary.csv', 'summary_sha256')):
            require(digest(directory / filename) == sr[field] == descriptor[field], 'segment file SHA differs: ' + filename)
        n = integer(sr['completed'], 'segment completion count', 1)
        jobs = plan['jobs'][offset:offset + n]
        require(len(jobs) == n and sr['completed_ids'] == [j['id'] for j in jobs], 'segment partition has missing/repeated jobs')
        require(sr['total_completed_operations'] == sum(int(j['args'][4]) * int(j['args'][5]) for j in jobs),
                'segment operation total differs')
        raw, lines = hashlib.sha256(), 0
        with gzip.open(directory / 'runs.jsonl.gz', 'rb') as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b''):
                raw.update(block)
                lines += block.count(b'\n')
        require(raw.hexdigest() == sr['raw_sha256'] and lines == n, 'segment raw identity/attempt count differs')
        with (directory / 'runs.jsonl.gz').open('rb') as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b''):
                combined_archive.update(block)
        csv_data.append((directory / 'summary.csv').read_bytes())
        segment_receipts.append(sr)
        segment_manifests.append(sm)
        offset += n
    require(offset == len(plan['jobs']), 'segments do not cover every original job')
    require(combined_archive.hexdigest() == digest(folder / 'runs.jsonl.gz'),
            'union archive is not the exact unchanged gzip-member concatenation')
    first, second = csv_data
    require(first.split(b'\n', 1)[0] == second.split(b'\n', 1)[0], 'segment CSV headers differ')
    require(hashlib.sha256(first + second.split(b'\n', 1)[1]).hexdigest() == digest(folder / 'summary.csv'),
            'union CSV is not the exact segment concatenation with one header')
    original, remainder = segment_receipts
    n = original['completed']
    stop = dict(id=plan['jobs'][n]['id'], error='total budget reached; remaining jobs unrun')
    require(original['expected'] == len(plan['jobs']) and original['complete'] is False and original['failures'] == [stop] and
            original['wall_seconds'] >= plan['total_budget_seconds'], 'original stop was not solely actual total-budget exhaustion')
    require(remainder['expected'] == len(plan['jobs']) - n and remainder['complete'] is True and remainder['failures'] == [],
            'remainder has missing or failed attempts')
    require(extension['preserved_budget_stop'] == stop and receipt['preserved_segment_stop_events'] == [stop] and
            receipt['initial_segment_complete'] is False, 'original budget failure marker was erased')
    require(extension['already_attempted_ids'] == [j['id'] for j in plan['jobs'][:n]] and
            extension['remaining_ids'] == [j['id'] for j in plan['jobs'][n:]], 'extension partition differs')
    require(extension['original_budget_seconds'] == receipt['original_budget_seconds'] == plan['total_budget_seconds'] and
            receipt['additional_budget_seconds'] == extra, 'budget disclosure differs')
    remaining_path, binding_path = ref_file(extension['remaining_plan']), ref_file(extension['existing_binary_binding'])
    remaining = dict(plan)
    remaining.update(jobs=plan['jobs'][n:], total_processes=len(plan['jobs']) - n,
                     total_operations=sum(int(j['args'][4]) * int(j['args'][5]) for j in plan['jobs'][n:]),
                     total_budget_seconds=extra,
                     execution_extension=dict(kind=kind, original_total_processes=plan['total_processes'],
                       original_total_operations=plan['total_operations'], first_unattempted_index=n,
                       original_budget_seconds=plan['total_budget_seconds']))
    require(read_json(remaining_path) == remaining, 'remaining plan changes scientific configuration or job order')
    binding = read_json(binding_path)
    require(binding['kind'] == kind and binding['not_a_build'] is True and
            binding['original_plan'] == extension['original_plan'] and
            binding['original_build_receipt'] == extension['original_build_receipt'] and
            binding['plan_sha256'] == digest(remaining_path), 'derived binding misrepresents its origin')
    for name in ('source_commit', 'source_sha256', 'binary', 'binary_sha256', 'features', 'rustc'):
        require(binding[name] == build[name], 'derived binding changed original build: ' + name)
    for sm, wanted_plan, wanted_plan_sha, wanted_build_sha in (
            (segment_manifests[0], plan, digest(args.plan), digest(args.build_receipt)),
            (segment_manifests[1], remaining, digest(remaining_path), digest(binding_path))):
        require(sm['plan'] == wanted_plan and sm['plan_sha256'] == wanted_plan_sha and
                sm['build_receipt_sha256'] == wanted_build_sha and sm['source_commit'] == build['source_commit'] and
                sm['binary_sha256'] == build['binary_sha256'], 'segment manifest identity differs')
    require(read_json(directories[1] / 'continuation-exit.json')['returncode'] == 0, 'continuation runner exit failed')
    near(receipt['wall_seconds'], sum(s['wall_seconds'] for s in segment_receipts), 'union segment wall sum')
    require(receipt['wall_seconds_scope'] == 'sum of segment runner intervals; excludes the between-segment gap',
            'union wall-clock scope missing')
    return dict(execution_budget_extended=True, segment_count=2, original_budget_seconds=plan['total_budget_seconds'],
                additional_budget_seconds=extra, original_attempts=n, remaining_attempts=len(plan['jobs']) - n,
                original_budget_stop_preserved=True, unchanged_compressed_members=True, new_build=False,
                scientific_configuration_changed=False)


def audit(args):
    root, folder = args.root.resolve(), args.campaign.resolve()
    plan, build = read_json(args.plan), read_json(args.build_receipt)
    manifest, receipt = read_json(folder / 'manifest.json'), read_json(folder / 'receipt.json')
    planned_ops = check_plan(plan)
    require(manifest['plan'] == plan, 'manifest embeds a different plan')
    require(manifest['plan_sha256'] == build['plan_sha256'] == digest(args.plan), 'plan identity differs')
    require(manifest['build_receipt_sha256'] == digest(args.build_receipt), 'build receipt identity differs')
    require(manifest['binary_sha256'] == build['binary_sha256'], 'manifest/build ELF identity differs')
    require(manifest['source_commit'] == build['source_commit'], 'source commit identity differs')
    require(build['features'] == [] and build['rustc'].startswith(plan['compiler']), 'features/compiler differ')
    require(build.get('source_unchanged') is True, 'source changed during executable build')
    require('--features' not in build['command'] and '--all-features' not in build['command'],
            'build command enables diagnostic features')
    mandatory = {'src/store.rs', 'src/lib.rs', 'Cargo.toml', 'Cargo.lock',
                 'research/33-full-engine-round8/harness/src/main.rs',
                 'research/33-full-engine-round8/harness/src/baseline.rs',
                 'research/33-full-engine-round8/harness/Cargo.toml',
                 'research/33-full-engine-round8/harness/Cargo.lock',
                 'research/33-full-engine-round8/scripts/run_campaign.py'}
    sources = build['source_sha256']
    require(mandatory <= set(sources), 'build receipt omits required execution source')
    require(sources['research/33-full-engine-round8/harness/src/baseline.rs'] ==
            '6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9',
            'Baseline is not the inherited fixed F source')
    for name, wanted in sources.items():
        path = Path(name)
        require(digest(path if path.is_absolute() else root / path) == wanted, 'frozen source differs: ' + name)
    archive, summary = folder / 'runs.jsonl.gz', folder / 'summary.csv'
    require(digest(archive) == receipt['archive_sha256'], 'compressed archive SHA differs')
    require(digest(summary) == receipt['summary_sha256'], 'summary CSV SHA differs')
    counts = dict(histograms=0, histogram_bins=0, latency_observations=0, percentile_checks=0,
                  p999_roles_admitted=0, arithmetic_formula_checks=0, csv_cells=0, csv_numeric_cells=0,
                  csv_null_cells=0, minimum_phase_ns=1 << 64, maximum_start_lag_fraction=0.0,
                  maximum_finish_spread_fraction=0.0, process_minus_worker_cpu_ns=[])
    raw_hash, expected, successful, failed = hashlib.sha256(), [], [], []
    records, total_ops, elf = 0, 0, None
    with gzip.open(archive, 'rb') as stream:
        for index, line in enumerate(stream):
            raw_hash.update(line)
            require(line.endswith(b'\n') and index < len(plan['jobs']), 'incomplete/extra archive record')
            record, job = json.loads(line), plan['jobs'][index]
            require(record['job'] == job, f'record {index}: skipped/reordered/replaced planned job')
            command = record['command']
            require(command[1:] == job['args'], 'executed argv differs')
            if elf is None:
                elf = Path(command[0])
                require(elf.is_absolute(), 'executed ELF path is not absolute')
            require(command[0] == str(elf), 'executed ELF path changed')
            stdout = record.get('stdout', '')
            require(isinstance(stdout, str), 'stdout not retained as text')
            require(record['stdout_sha256'] == hashlib.sha256(stdout.encode('utf-8')).hexdigest(),
                    f"job {job['id']}: stdout SHA differs")
            records += 1
            if 'error' in record:
                failed.append(job['id'])
                continue
            require(record.get('exit_code') == 0, 'failed exit without error marker')
            try:
                wanted = check_row(job, json.loads(stdout), counts)
            except (AuditError, KeyError, TypeError, ValueError) as error:
                raise AuditError(f"job {job['id']}: {error}") from error
            expected.append(wanted)
            successful.append(job['id'])
            total_ops += wanted['operations']
    require(raw_hash.hexdigest() == receipt['raw_sha256'], 'uncompressed archive SHA differs')
    require(records == len(plan['jobs']), 'not every planned process has an archived result')
    require(not failed and receipt['failures'] == [], 'campaign has failed/unrun jobs')
    require(receipt['expected'] == len(plan['jobs']) and receipt['completed'] == len(successful),
            'receipt process counts differ')
    require(receipt['completed_ids'] == successful, 'receipt completion IDs/order differ')
    require(total_ops == planned_ops == receipt['total_completed_operations'], 'operation totals differ')
    require(receipt['source_changed'] == [] and receipt['binary_unchanged'] is True and
            receipt['complete'] is True, 'runner did not establish immutable complete campaign')
    check_csv(summary, expected, counts)
    execution = check_budget_extension(args, root, folder, plan, build, manifest, receipt)
    require(elf is not None, 'no executed ELF')
    elf = args.binary.resolve() if args.binary else elf
    elf_check = 'verified_current_bytes'
    if elf.exists():
        require(digest(elf) == build['binary_sha256'], 'actual ELF bytes differ from build receipt')
    else:
        require(args.allow_missing_elf, 'ELF absent; --allow-missing-elf explicitly permits a disclosed archive-only audit')
        elf_check = 'unavailable_receipt_identity_only'
    gaps = counts.pop('process_minus_worker_cpu_ns')
    counts['minimum_process_minus_worker_cpu_ns'] = min(gaps)
    counts['maximum_process_minus_worker_cpu_ns'] = max(gaps)
    return dict(status='passed', schema=1, audited_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                independent=True, imported_runner_or_harness=False, archived_processes=records,
                execution=execution,
                planned_processes=len(plan['jobs']), stdout_sha256_checks=records,
                source_sha256_checks=len(sources), total_completed_operations=total_ops, metrics=counts,
                plan_sha256=digest(args.plan), build_receipt_sha256=digest(args.build_receipt),
                campaign_receipt_sha256=digest(folder / 'receipt.json'), archive_sha256=receipt['archive_sha256'],
                raw_sha256=receipt['raw_sha256'], summary_sha256=receipt['summary_sha256'],
                binary_sha256=build['binary_sha256'], binary_path=str(elf), elf_check=elf_check,
                source_commit=build['source_commit'], source_sha256=sources,
                limitations=[
                    'Recomputes archived observations and identities, not concurrent final states or linearizability histories.',
                    'Process and worker CPU clock intervals differ; their values are not required to be equal.',
                    'Fixed-work phases lose concurrency after workers finish; exact histograms do not establish an arrival-queue SLO.',
                    'RSS/PSS includes process fixtures and allocator retention; Kevy empty-table cleanup may outlive Store Drop.',
                    'Source/artifact identity does not supply unavailable PMU/coherence or physical-host evidence.'])


def main():
    root = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=root)
    parser.add_argument('--campaign', type=Path, default=root / 'research/33-full-engine-round8/results/campaign')
    parser.add_argument('--plan', type=Path, default=root / 'research/33-full-engine-round8/PLAN.json')
    parser.add_argument('--build-receipt', type=Path, required=True)
    parser.add_argument('--binary', type=Path, help='Relocated ELF; default is archived absolute path')
    parser.add_argument('--allow-missing-elf', action='store_true', help='Explicitly disclose archive-only identity')
    parser.add_argument('--output', type=Path, help='Optional audit JSON artifact; stdout always contains result')
    args = parser.parse_args()
    try:
        result, code = audit(args), 0
    except (AuditError, OSError, EOFError, KeyError, TypeError, ValueError, csv.Error) as error:
        result, code = dict(status='failed', independent=True, imported_runner_or_harness=False,
                            error=str(error), error_type=type(error).__name__), 1
    rendered = json.dumps(result, indent=2, sort_keys=True) + '\n'
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding='utf-8')
    sys.stdout.write(rendered)
    raise SystemExit(code)


if __name__ == '__main__':
    main()
