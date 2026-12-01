#!/usr/bin/env python3
"""Independently audit completed adjacent-screen records; never run an engine."""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import math
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
PERIODS = {'changing_write': [1], 'mixed20': [1, 0, 0, 0, 0], 'mixed50': [0, 1], 'mixed_tx': [1, 2, 0, 0]}
ROLES = ['read', 'write', 'transaction']
RATIOS = [('s3', 'base'), ('s4', 'base'), ('s4', 's3'), ('s3', 'kevy'), ('s4', 'kevy'), ('base', 'kevy')]
METRICS = ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op']
METRICS += [f'{boundary}.{name}' for boundary in ('sampled_peak', 'memory_before', 'memory_after') for name in ('rss_kib', 'pss_kib')]
METRICS += [f'roles.{role}.{boundary}.{q}' for role in ROLES for boundary in ('request', 'api') for q in ('p95_ns', 'p99_ns', 'p999_ns')]


def require(value, label):
    if not value:
        raise ValueError(label)


def near(a, b, label):
    require(math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9), label)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def metric(row, name):
    for part in name.split('.'):
        row = row[part]
    return row


def stats(values):
    return dict(per_rep=values, median=statistics.median(values), minimum=min(values), maximum=max(values))


def validate_raw(raw):
    """Separate arithmetic implementation for this throughput-only cohort."""
    config, workers = raw['config'], raw['workers']
    require(config['pass'] == 'throughput' and config['fault_kind'] == 'none' and config['stop_mode'] == 'keep-callers', 'untimed throughput mode')
    require(raw['data_valid'] and not raw['stop']['aborted'], 'successful measurement')
    require(len(workers) == config['threads'], 'worker count')
    require(sorted(w['worker_id'] for w in workers) == list(range(config['threads'])), 'worker IDs')
    require(sorted(w['threshold_ordinal'] for w in workers) == list(range(1, config['threads'] + 1)), 'threshold ordinals')
    common = raw['stop']['common_stop_ns']
    require(common is not None and raw['stop']['thresholds_reached'] == config['threads'], 'all callers reached common stop')
    role_totals = Counter()
    period = PERIODS[config['work']]
    for worker in workers:
        n = worker['actual_operations']
        require(worker['error'] is None and n >= config['operations_per_thread'], 'complete common-prefix quota')
        require(0 <= worker['start_ns'] <= worker['threshold_ns'] <= common <= worker['stop_observed_ns'] <= worker['end_ns'] <= raw['cpu_window_wall_ns'], 'worker timing order')
        # Explicit cycle enumeration, independent of the producer verifier's
        # quotient/remainder calculation. No timed process is running here.
        counts = Counter(period[(i + worker['worker_id']) % len(period)] for i in range(n))
        require(worker['roles'] == [counts[k] for k in range(3)], 'actual worker-role population')
        role_totals.update(counts)
    n = sum(w['actual_operations'] for w in workers)
    require(n == raw['operations'] == sum(role_totals.values()), 'actual operation denominator')
    require(raw['logical_mutations'] == role_totals[1] + 2 * role_totals[2], 'logical mutation ledger')
    require(raw['process_cpu_ns'] == raw['process_cpu_after_ns'] - raw['process_cpu_before_ns'], 'process CPU endpoints')
    require(raw['worker_cpu_ns'] == sum(w['thread_cpu_ns'] for w in workers), 'worker CPU sum')
    require(raw['process_cpu_ns'] >= raw['worker_cpu_ns'] >= 0, 'process versus worker CPU scope')
    near(raw['cpu_ns_op'], raw['process_cpu_ns'] / n, 'process CPU ns/op')
    near(raw['worker_cpu_ns_op'], raw['worker_cpu_ns'] / n, 'worker CPU ns/op')
    near(raw['ops_s'], n * 1e9 / raw['worker_service_wall_ns'], 'actual operations / last-completion window')
    near(raw['mean_cpu_cores'], raw['process_cpu_ns'] / raw['cpu_window_wall_ns'], 'CPU cores window')
    ends = [w['end_ns'] for w in workers]
    require(max(ends) == raw['last_worker_end_ns'] == raw['worker_service_wall_ns'], 'last completion')
    require(min(ends) == raw['first_worker_end_ns'], 'first completion')
    require(raw['drain_tail_ns'] == max(ends) - min(ends), 'first/last completion span')
    require(raw['stop']['common_stop_drain_ns'] == max(ends) - common, 'final in-flight drain')
    near(raw['stop']['common_stop_drain_fraction'], (max(ends) - common) / max(ends), 'common-stop drain fraction')
    require(raw['stop']['first_threshold_ns'] == min(w['threshold_ns'] for w in workers), 'first threshold')
    require(raw['stop']['last_threshold_ns'] == max(w['threshold_ns'] for w in workers), 'last threshold')
    oracle = raw['oracle']
    require(oracle['live_full_payload_keys'] == oracle['recovered_full_payload_keys'] == config['keys'], 'full-value live/reopen coverage')
    require(oracle['clean_reopen'] and oracle['exact_version_counters'] and not oracle['sigkill'], 'clean reopen exact-version oracle')
    require(oracle['logical_mutation_count'] == raw['logical_mutations'], 'oracle mutation count')
    samples, bounds = raw['memory_samples'], raw['memory_samples_bounds_ns']
    require(len(samples) == len(bounds) == raw['memory_sample_count'] >= 2, 'memory population')
    require(all([s['start_ns'], s['end_ns']] == b for s, b in zip(samples, bounds)), 'memory interval records')
    require(all(0 <= a <= b <= raw['cpu_window_wall_ns'] for a, b in bounds), 'memory interval within CPU window')
    require(all(bounds[i][1] <= bounds[i + 1][0] for i in range(len(bounds) - 1)), 'memory sample order')
    require(bounds[-1][0] >= max(ends), 'memory endpoint after worker joins')
    require(raw['memory_max_interval_ns'] == max(bounds[i + 1][0] - bounds[i][0] for i in range(len(bounds) - 1)), 'memory sampling gap')
    for name in ('rss_kib', 'pss_kib'):
        observed = [s[name] for s in samples if s[name] is not None]
        require(raw['sampled_peak'][name] == (max(observed) if observed else None), 'sampled memory maximum')
        require(raw['memory_after'][name] == samples[-1][name], 'sampled memory endpoint')
    for role_id, name in enumerate(ROLES):
        role = raw['roles'][name]
        require(role['operations'] == role_totals[role_id], 'role total')
        for boundary in ('request', 'api'):
            hist = role[boundary]
            require(hist['samples'] == 0 and hist['buckets'] == [], 'throughput pass has no request clocks/histogram population')
            require(hist['p999_min_samples'] == 100000 and all(hist[name] is None for name in ('p95_ns', 'p99_ns', 'p999_ns')), 'no unqualified latency claims')
    amounts = [w['actual_operations'] for w in workers]
    return dict(passed=True, operations=n, memory_samples=len(samples), qualified_populations=0,
        worker_actual_operations=amounts, worker_weights=[x / n for x in amounts],
        max_min_worker_operations=max(amounts) / min(amounts),
        extra_operations_over_minimum=n - config['threads'] * config['operations_per_thread'],
        common_stop_drain_fraction=raw['stop']['common_stop_drain_fraction'],
        role_operations=[role_totals[k] for k in range(3)])


def reconstruct_pairs(rows):
    groups = defaultdict(dict)
    for row in rows:
        cell = tuple(row[k] for k in ('work', 'threads', 'payload', 'pass'))
        identity = row['rep'], row['variant']
        require(identity not in groups[cell], 'duplicate repetition/variant identity')
        groups[cell][identity] = row
    pairs = []
    for cell, group in sorted(groups.items()):
        labels = {label for rep, label in group}
        for numerator, denominator in RATIOS:
            if numerator not in labels or denominator not in labels:
                continue
            summaries = {}
            for name in METRICS:
                values, missing, absolutes, repetitions = [], [], [], []
                for rep in range(3):
                    left, right = metric(group[rep, numerator], name), metric(group[rep, denominator], name)
                    absolutes.append(dict(rep=rep, numerator=left, denominator=right))
                    if left is None or right is None or right <= 0:
                        missing.append(rep)
                    else:
                        values.append(left / right)
                        repetitions.append(rep)
                summaries[name] = dict(repetitions=repetitions, per_rep=values, absolute_per_rep=absolutes,
                    missing_repetitions=missing, median=statistics.median(values) if values else None,
                    minimum=min(values) if values else None, maximum=max(values) if values else None,
                    favorable=sum(value > 1 if name == 'ops_s' else value < 1 for value in values))
            pairs.append(dict(zip(('work', 'threads', 'payload', 'pass'), cell)) | dict(ratio=numerator + '/' + denominator, metrics=summaries))
    return pairs


def audit(directory, plan_path, report_path):
    plan, builds = read(directory / 'plan.json'), read(directory / 'builds.json')
    build_receipts = read(directory / 'build-receipt-hashes.json')
    rows = [json.loads(line) for line in (directory / 'rows.jsonl').read_text().splitlines()]
    require(len(rows) == len(plan['specs']) == 105, 'complete 105-process screen')
    require(plan['options']['repetitions'] == 3 and plan['options']['passes'] == ['throughput'], 'frozen three-round throughput screen')
    require(plan['options']['operations'] == 2000 and plan['options']['keys'] == 1024 and plan['options']['minimum_samples'] == 0, 'frozen short screen size')
    require([x['label'] for x in plan['variants']] == ['base', 's3', 's4', 'kevy'], 'frozen variant labels')
    require(set(builds) == set(build_receipts) == {'base', 's3', 's4', 'kevy'}, 'complete build bindings')
    require(read(directory / 'execution-start.json')['plan_sha256'] == sha(directory / 'plan.json'), 'exclusive attempt marker matches plan')
    provenance = {name: sha(directory / name) for name in ('plan.json', 'builds.json', 'build-receipt-hashes.json', 'execution-start.json', 'rows.jsonl', 'pairs.json', 'verification.json', 'environment.json')}
    for name in ('adjacent.py', 'run.py', 'verify.py'):
        require(sha(directory / ('source-' + name)) == plan['source_sha256'][name], 'archived runner source hash')
    baseline = builds['base']
    require(baseline['git_head'] == 'af3f425c13d345e168eddb91dec60ee53baee237', 'original frozen baseline revision')
    require(baseline['git_tracked_changes'] == [], 'baseline production sources unchanged')
    require(builds['kevy'] == baseline, 'official Kevy and baseline use the same original-baseline ELF')
    for label, build in builds.items():
        require(build['rustc'].startswith('rustc 1.100.0 ') and build['source_unchanged_during_build'], 'qualified Rust build')
        require(build['rustc'] == baseline['rustc'] and build['build_environment'] == baseline['build_environment'], 'common compiler/environment')
        for name in ('main.rs', 'Cargo.toml', 'Cargo.lock'):
            require(build['source_files']['research/parallel-batched/' + name] == plan['source_sha256'][name], 'identical harness build input')
        require(sha(Path(build['binary'])) == build['binary_sha256'], 'retained ELF matches archived measured hash')
        require(sha(Path(build_receipts[label]['path'])) == build_receipts[label]['sha256'], 'original build receipt remains unchanged')
    source_names = set(builds['s3']['source_files']) | set(builds['s4']['source_files'])
    s3_s4_differences = [name for name in sorted(source_names) if builds['s3']['source_files'].get(name) != builds['s4']['source_files'].get(name)]
    blocks = defaultdict(list)
    for spec in plan['specs']:
        blocks[spec['block']].append(spec)
    require(len(blocks) == 27, '27 case/repetition blocks')
    seen_cells = Counter()
    for block, specs in blocks.items():
        first = specs[0]
        require(all(tuple(s[k] for k in ('work', 'threads', 'payload', 'rep')) == tuple(first[k] for k in ('work', 'threads', 'payload', 'rep')) for s in specs), 'homogeneous adjacent block')
        labels = ['base', 's3', 's4'] + ([] if first['work'] == 'mixed_tx' else ['kevy'])
        offset = first['rep'] % len(labels)
        require([s['variant'] for s in specs] == labels[offset:] + labels[:offset], 'declared adjacent rotation')
        require([s['within_block'] for s in specs] == list(range(len(specs))), 'block order ordinals')
        seen_cells[tuple(first[k] for k in ('work', 'threads', 'payload', 'rep'))] += 1
    require(len(seen_cells) == 27 and all(n == 1 for n in seen_cells.values()), 'one unique block per case/repetition')
    require(len(plan['omitted']) == 3 and all(x['variant'] == 'kevy' and x['work'] == 'mixed_tx' for x in plan['omitted']), 'explicit non-equivalent Kevy transaction omissions')
    variants = {x['label']: x for x in plan['variants']}
    processes, old_end = [], None
    verification = read(directory / 'verification.json')
    for row, spec, stored_check in zip(rows, plan['specs'], verification):
        require(all(row[name] == value for name, value in spec.items()), 'row/planned identity')
        receipt_path = directory / (spec['id'] + '.json')
        receipt = read(receipt_path)
        require(receipt['spec'] == spec and receipt['status'] == 'ok' and receipt['returncode'] == 0, 'successful original receipt')
        require(receipt['binary_sha256'] == builds[spec['variant']]['binary_sha256'], 'variant-specific measured ELF')
        require(receipt['variant_build_receipt'] == build_receipts[spec['variant']], 'variant build receipt binding')
        require(receipt['argv'][0] == builds[spec['variant']]['binary'], 'command invokes selected ELF')
        require(receipt['start_utc_ns'] <= receipt['end_utc_ns'], 'process UTC order')
        if old_end is not None:
            require(old_end <= receipt['start_utc_ns'], 'no overlap between measured processes')
        old_end = receipt['end_utc_ns']
        raw = json.loads(receipt['stdout'])
        require(all(row[name] == value for name, value in raw.items()), 'row equals original stdout')
        require(spec['engine'] == variants[spec['variant']]['engine'], 'label/engine binding')
        config = raw['config']
        expected = dict(engine=spec['engine'], work=spec['work'], threads=spec['threads'], payload=spec['payload'],
            operations_per_thread=spec['operations_per_thread'], seed=plan['options']['seed'] + spec['rep'],
            keys=plan['options']['keys'], shards=plan['options']['shards'], cpus=plan['options']['cpus'],
            directory=str(directory / 'data' / spec['id']))
        require(all(config[name] == value for name, value in expected.items()), 'exact command configuration')
        review = validate_raw(raw)
        require(stored_check == dict(id=spec['id'], variant=spec['variant'], passed=True,
            operations=review['operations'], memory_samples=review['memory_samples'], qualified_populations=0), 'producer per-process verification')
        processes.append(dict(id=spec['id'], variant=spec['variant'], work=spec['work'], threads=spec['threads'], payload=spec['payload'], rep=spec['rep'], **review))
        provenance[receipt_path.name] = sha(receipt_path)
    require(len(verification) == len(processes) == 105, 'all process checks accounted for')
    comparisons = reconstruct_pairs(rows)
    require(comparisons == read(directory / 'pairs.json') and len(comparisons) == 51, 'all 51 paired cells reconstructed independently')
    by_pair = {(p['work'], p['threads'], p['payload'], p['ratio']): p for p in comparisons}
    cells = []
    for case in plan['cases']:
        chosen = [r for r in rows if all(r[k] == case[k] for k in ('work', 'threads', 'payload'))]
        variant_metrics = {}
        for label in ['base', 's3', 's4', 'kevy']:
            selected = sorted([r for r in chosen if r['variant'] == label], key=lambda r: r['rep'])
            if not selected:
                continue
            variant_metrics[label] = {name: stats([metric(r, name) for r in selected]) for name in METRICS[:9]}
            variant_metrics[label]['operations'] = stats([r['operations'] for r in selected])
            variant_metrics[label]['worker_actual_operations'] = [[w['actual_operations'] for w in r['workers']] for r in selected]
            variant_metrics[label]['worker_max_min'] = stats([max(w['actual_operations'] for w in r['workers']) / min(w['actual_operations'] for w in r['workers']) for r in selected])
            variant_metrics[label]['common_stop_drain_fraction'] = stats([r['stop']['common_stop_drain_fraction'] for r in selected])
        cells.append(dict(**case, variants=variant_metrics, comparisons={ratio: by_pair[(case['work'], case['threads'], case['payload'], ratio)]['metrics']
            for ratio in ('s3/base', 's4/base', 's4/s3', 's3/kevy', 's4/kevy', 'base/kevy') if (case['work'], case['threads'], case['payload'], ratio) in by_pair}))
    target = by_pair['changing_write', 4, 4096, 's4/base']['metrics']
    gate = dict(target='changing_write / 4 callers / 4096 B; S4 versus original af3f425 baseline',
        throughput_ratios=target['ops_s'], process_cpu_ratios=target['cpu_ns_op'], worker_cpu_ratios=target['worker_cpu_ns_op'],
        all_three_throughput_improved=target['ops_s']['favorable'] == 3,
        all_three_process_cpu_improved=target['cpu_ns_op']['favorable'] == 3,
        all_three_worker_cpu_improved=target['worker_cpu_ns_op']['favorable'] == 3,
        preregistered_primary_conditions=dict(
            throughput_all_three_above_one=all(value > 1 for value in target['ops_s']['per_rep']),
            throughput_paired_median_at_least_1_05=target['ops_s']['median'] >= 1.05,
            process_cpu_paired_median_at_most_1_05=target['cpu_ns_op']['median'] <= 1.05),
        throughput_regressed_repetitions=[i for i, value in enumerate(target['ops_s']['per_rep']) if value < 1],
        process_cpu_regressed_repetitions=[i for i, value in enumerate(target['cpu_ns_op']['per_rep']) if value > 1],
        adoption_supported=False, recommendation='Stop this frozen S4 adoption/threshold-search attempt; do not select rounds or rerun for a favorable outcome. Preserve the default serial path. Separate requested qualified tails are behavior characterization and cannot rescue this untimed-throughput/CPU gate.')
    gate['preregistered_local_adoption_gate_passed'] = all(gate['preregistered_primary_conditions'].values())
    gate['guard_cells'] = []
    for cell in cells:
        if (cell['work'], cell['threads'], cell['payload']) == ('changing_write', 4, 4096):
            continue
        m = cell['comparisons']['s4/base']
        gate['guard_cells'].append(dict(work=cell['work'], threads=cell['threads'], payload=cell['payload'],
            throughput_all_three_below_0_95=all(value < .95 for value in m['ops_s']['per_rep']),
            process_cpu_all_three_above_1_05=all(value > 1.05 for value in m['cpu_ns_op']['per_rep']),
            qualified_tail_guard='not evaluated: this cohort has no latency observations'))
    require(not gate['all_three_throughput_improved'] and not gate['all_three_process_cpu_improved'], 'observed primary stop condition')
    require(not gate['preregistered_local_adoption_gate_passed'], 'preregistered primary gate failed')
    plan_text = plan_path.read_text()
    report = dict(schema='independent-adjacent-screen-audit-v1', reviewed_utc=datetime.now(timezone.utc).isoformat(),
        passed=True, processes=105, blocks=27, cases=9, paired_cells=51, performance_runs_added=0,
        operations=sum(p['operations'] for p in processes), memory_samples=sum(p['memory_samples'] for p in processes),
        qualified_latency_populations=0, input_sha256=provenance, independent_auditor_sha256=sha(Path(__file__)),
        preregistered_plan=dict(path=str(plan_path), sha256=sha(plan_path), text=plan_text),
        measured_builds={label: {name: b[name] for name in ('binary_sha256', 'binary', 'git_head', 'git_tracked_changes', 'harness_features')} for label, b in builds.items()},
        s3_s4_differing_build_inputs=s3_s4_differences,
        controller_review=dict(adjacent_rotation_verified=True, fully_latin_position_balanced=False,
            three_rounds_four_variants='One starting-position omitted per case; order/device variation is not eliminated.',
            variant_labels_not_engine_names_used_for_pairing=True, fixed_baseline_not_same_elf_serial=True,
            common_harness_compiler_environment_verified=True, exclusive_attempt_marker_verified=True,
            original_receipts_and_source_hashes_verified=True, automatic_retries=False,
            process_windows_do_not_overlap=True, measurement_pass='throughput: no per-request clock or histogram',
            physical_host_exclusivity='not established by guest lock', independent_randomstate_sharding=True),
        process_checks=processes, cells_detail=cells, comparisons=comparisons, primary_gate=gate)
    (directory / 'independent-audit.json').write_text(json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False) + '\n')
    report_path.write_text(render_report(report))
    print(json.dumps(dict(passed=True, processes=105, operations=report['operations'], memory_samples=report['memory_samples'],
        target_throughput=target['ops_s']['per_rep'], target_cpu=target['cpu_ns_op']['per_rep'],
        s3_s4_differing_inputs=s3_s4_differences, recommendation='stop S4 adoption/search; characterize tails separately', report=str(report_path))))


def render_report(audit):
    cells = audit['cells_detail']
    gate = audit['primary_gate']
    fmt = lambda values: ', '.join(f'{x:.5f}' for x in values)
    interval = lambda x: f'{x["median"]:.3f} [{x["minimum"]:.3f}, {x["maximum"]:.3f}]'
    lines = ['# Independent audit: adjacent-screen', '',
        '**Recommendation: stop the frozen S4 adoption/search attempt.** The declared target has a throughput regression in one of three rounds '
        'and a process CPU/op regression in all three. Do not select favorable rounds or use clocked-tail runs to reverse this untimed-screen decision. '
        'This rejects the present admission-gate implementation as an adopted improvement; it does not reject parallel persistence or the independently reproduced isolated I/O benefit.', '',
        f'Reviewed {audit["reviewed_utc"]}. **105/105 original receipts, 27 adjacent blocks, 9 cases and 51 paired comparison cells pass independent reconstruction.** '
        f'Verified {audit["operations"]:,} actual completed requests and {audit["memory_samples"]:,} retained memory samples. No benchmark process was added.', '',
        '## The comparator is the original baseline', '',
        '| Variant | Engine | Measured ELF SHA256 |', '|---|---|---|']
    for label, engine in [('base', 'nazo'), ('s3', 'nazo_parallel'), ('s4', 'nazo_parallel'), ('kevy', 'kevy')]:
        lines.append(f'| {label} | {engine} | `{audit["measured_builds"][label]["binary_sha256"]}` |')
    lines += ['', '`base` is the unchanged production-source revision `af3f425c13d345e168eddb91dec60ee53baee237`, '
        'not serial mode in the S3/S4 ELF. Official Kevy and `base` share that baseline ELF. '
        'All variants have identical harness main.rs/Cargo.toml/Cargo.lock, Rust 1.100.0 and recorded build flags; baseline omits the parallel harness feature. '
        'S3 and S4 differ in these recorded build inputs: ' + ', '.join('`' + name + '`' for name in audit['s3_s4_differing_build_inputs']) + '.', '',
        'The runner binds by variant label, so the two `nazo_parallel` binaries remain distinct. Original receipt ELF identities and retained binaries match; '
        'raw stdout equals each rows.jsonl record; all commands match planned engine/case/seed/CPU allowlist. The exclusive attempt marker, archived sources '
        'and every adjacent rotation were checked. Three rounds across four variants are not a complete Latin positional balance. '
        'Guest process windows do not overlap; guest locking does not establish exclusive physical-host hardware.', '',
        '## Primary target: changing_write, four callers, 4 KiB', '',
        '| S4 / original baseline | Repetition 0 | Repetition 1 | Repetition 2 | Favorable rounds |',
        '|---|---:|---:|---:|---:|']
    for label, key in [('Throughput (higher is better)', 'throughput_ratios'), ('Process CPU/op (lower is better)', 'process_cpu_ratios'), ('Worker CPU/op (lower is better)', 'worker_cpu_ratios')]:
        x = gate[key]
        lines.append(f'| {label} | ' + ' | '.join(f'{v:.6f}' for v in x['per_rep']) + f' | {x["favorable"]}/3 |')
    conditions = gate['preregistered_primary_conditions']
    lines += ['', 'The exact preregistered primary requirement was: throughput improves in every round, its paired median is at least 1.05, '
        'and process CPU/op paired median is at most 1.05. The three respective checks are '
        f'**{conditions["throughput_all_three_above_one"]}, {conditions["throughput_paired_median_at_least_1_05"]}, {conditions["process_cpu_paired_median_at_most_1_05"]}**. '
        f'Throughput median is {gate["throughput_ratios"]["median"]:.6f}; CPU/op median is {gate["process_cpu_ratios"]["median"]:.6f}. '
        'The adoption gate therefore fails. Lower CPU in every round was not required; the actual 5% median tolerance is applied here.', '',
        'The CPU direction also appears in worker CPU, so it cannot be assigned solely to the parent memory sampler. '
        'The primary condition fails without needing a post-hoc threshold or latency result. The full original preregistration is preserved in the audit JSON.', '',
        '## All nine cells: S4 / original baseline', '',
        'Entries are median [minimum, maximum] of the three paired ratios, followed by the number of favorable rounds. '
        'They are not ratios of pooled totals or ratios of independent medians.', '',
        '| Work | Callers | B | Throughput ratio | CPU/op ratio | Peak RSS ratio | Peak PSS ratio |',
        '|---|---:|---:|---|---|---|---|']
    for cell in cells:
        m = cell['comparisons']['s4/base']
        entries = [f'{interval(m[name])}; {m[name]["favorable"]}/3' for name in ('ops_s', 'cpu_ns_op', 'sampled_peak.rss_kib', 'sampled_peak.pss_kib')]
        lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | ' + ' | '.join(entries) + ' |')
    hard_guards = [g for g in gate['guard_cells'] if g['throughput_all_three_below_0_95'] or g['process_cpu_all_three_above_1_05']]
    lines += ['', 'The guard check separately records whether **all three** original-baseline ratios cross throughput <0.95 or process CPU/op >1.05. '
        + ('Crossed guards: ' + '; '.join(f'{g["work"]}/{g["threads"]}/{g["payload"]}: throughput={g["throughput_all_three_below_0_95"]}, CPU={g["process_cpu_all_three_above_1_05"]}' for g in hard_guards) + '.'
           if hard_guards else 'No additional guard crosses either full three-round threshold in this screen.')
        + ' The qualified-tail >1.10 guard is not evaluated here. The primary failure already prevents adoption.']
    lines += ['', '## S3 and the single S4 intervention', '',
        '| Work | Callers | B | S3/base throughput | S3/base CPU/op | S4/S3 throughput | S4/S3 CPU/op |',
        '|---|---:|---:|---|---|---|---|']
    for cell in cells:
        entries = [f'{interval(cell["comparisons"][ratio][name])}; {cell["comparisons"][ratio][name]["favorable"]}/3'
                   for ratio in ('s3/base', 's4/s3') for name in ('ops_s', 'cpu_ns_op')]
        lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | ' + ' | '.join(entries) + ' |')
    lines += ['', 'The two-caller write/mixed20, 64 B/4 KiB cells are explicit admission-wait guards. With one active lane and one queued singleton, '
        'the S4 second lane remains idle until admission becomes possible. Having no timer does not remove that wait. '
        'Interpret these cells as the measured cost of the frozen gate, without deleting unfavorable or noisy rounds.', '',
        '## Official Kevy controls', '',
        '| Work | Callers | B | S4/Kevy throughput | S4/Kevy CPU/op | Base/Kevy throughput | Base/Kevy CPU/op |',
        '|---|---:|---:|---|---|---|---|']
    for cell in cells:
        if 's4/kevy' not in cell['comparisons']:
            continue
        entries = [f'{interval(cell["comparisons"][ratio][name])}; {cell["comparisons"][ratio][name]["favorable"]}/3'
                   for ratio in ('s4/kevy', 'base/kevy') for name in ('ops_s', 'cpu_ns_op')]
        lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | ' + ' | '.join(entries) + ' |')
    lines += ['', 'Kevy mixed_tx is deliberately absent: this experiment does not assert equivalent durable cross-shard crash atomicity. '
        'No fabricated Kevy transaction number is included.', '',
        '## Actual work, weights, resources and remaining scope', '',
        '| Primary-target variant | Actual operations, repetitions 0/1/2 | Process CPU/op µs, repetitions 0/1/2 | Maximum/minimum caller operations, repetitions 0/1/2 |',
        '|---|---|---|---|']
    primary = next(c for c in cells if (c['work'], c['threads'], c['payload']) == ('changing_write', 4, 4096))
    for label, m in primary['variants'].items():
        lines.append(f'| {label} | ' + ', '.join(str(x) for x in m['operations']['per_rep']) + ' | ' +
            ', '.join(f'{x/1000:.3f}' for x in m['cpu_ns_op']['per_rep']) + ' | ' + fmt(m['worker_max_min']['per_rep']) + ' |')
    max_drain = max(p['common_stop_drain_fraction'] for p in audit['process_checks'])
    max_weight = max(p['max_min_worker_operations'] for p in audit['process_checks'])
    lines += ['', f'Every caller reaches its fixed 2,000-request common prefix and continues real work until the common stop. '
        f'All extra requests and final in-flight drain are retained. Across all processes the largest caller max/min operation ratio is {max_weight:.5f}; '
        f'the largest final-drain fraction is {max_drain:.3%}. Unequal caller contributions are recorded, not silently reweighted.', '',
        'Process and worker CPU/op use actual completed requests as the denominator and are recorded in ns/op. Throughput uses the last-completion service window. '
        'RSS/PSS are KiB; peak is the maximum of retained samples during the CPU window, with before and endpoint values preserved separately. '
        'Sampling can miss shorter peaks. The JSON retains all 51 comparisons, including peak/endpoint RSS/PSS and each process’s worker counts.', '',
        'This is a short closed-loop screen: three rotated adjacent blocks per case, guest CPU IDs, per-process RandomState sharding and no separate timed steady-state warmup. '
        'The common seed does not force identical shard collisions. These limits argue against a universal speed claim or CPU attribution; '
        'they do not justify ignoring the predeclared failed screen.', '',
        '**No P95/P99/P99.9 population exists in this throughput pass.** The separately frozen, qualified latency study may describe the gate’s tail behavior, '
        'two-caller admission waiting and reader propagation. Its clocked throughput cannot rescue the failed uninstrumented adoption gate. '
        'Do not add threshold searches or favorable-run retries. Keep serial as default and retain S3/S4 as research evidence.', '',
        'Evidence: `results/adjacent-screen/independent-audit.json` contains the independent per-process reconstruction, all source/ELF receipts, '
        'paired factors, worker weights, resource endpoints, preregistered plan and stop recommendation. The upstream isolated four-file/same-file parallel I/O '
        'benefit remains separate valid evidence for continued architectural research.', '']
    return '\n'.join(lines)


def main():
    root = HERE.parents[2]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--directory', type=Path, default=root / 'results/adjacent-screen')
    parser.add_argument('--plan', type=Path, default=HERE / 'S4_PLAN.zh_CN.md')
    parser.add_argument('--report', type=Path, default=HERE / 'AUDIT_ADJACENT_SCREEN.md')
    parser.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = parser.parse_args()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        audit(args.directory.resolve(), args.plan.resolve(), args.report.resolve())


if __name__ == '__main__':
    main()
