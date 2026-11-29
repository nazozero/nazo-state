#!/usr/bin/env python3
"""Summarize the complete, independently audited C2 panel from its small CSV.

No benchmark, raw histogram/archive read, runner import, or partial-panel mode.
Use --self-test before results exist; it reads only the frozen plan.
"""
import argparse
import csv
from datetime import datetime, timezone
import hashlib
import io
import json
import math
from pathlib import Path
import statistics
import sys

HERE = Path(__file__).resolve().parent
PLAN_SHA = '027f15c32ef1857638931bbe53ad5e52e1af8f5338c2edb5fcb2044370b8be91'
BUILD_SHA = '771dd6316ce4a45f39f553311bd577e3017829e5365a9321ea93ca13f5c9ff3c'
RUNNER_SHA = 'a197177e30dd2880bc4617400a93df91f2b94d50f9290aef14c6e942d8bbf7aa'
AUDITOR_SHA = '99c62696774976dba9ea7c92d7e5e337de0dd192b796c11e701f0b62cc60cbd2'
CORE_SHA = 'd282a429d8bb67f817792e3013757179d7cf21fe5f1221ffd0a7a4c7c7b3053f'
ELF_SHA = 'be5755e312870405415326c950c9d607d2e842163403372cbb7bddfcd89dfb81'
LABELS = {'baseline': 'F7', 'retirement': 'C1', 'candidate': 'C2'}
PAIRS = (('retirement', 'baseline'), ('candidate', 'retirement'), ('candidate', 'baseline'))
PRIMARY = ('throughput_ops_per_s', 'process_cpu_ns_per_op', 'read_p99_ns',
           'read_p999_ns', 'write_p99_ns', 'write_p999_ns')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def metric(name, phase, direction, unit, field=None, divisor=None, scale=1):
    return dict(name=name, phase=phase, direction=direction, unit=unit,
                field=field or name, divisor=divisor, scale=scale,
                primary=name in PRIMARY)


METRICS = [
    metric('throughput_ops_per_s', 'throughput', 'higher', 'operations/s', 'ops_per_s'),
    metric('process_cpu_ns_per_op', 'throughput', 'lower', 'ns/operation', 'phase_cpu_ns_per_op'),
    *[metric(f'{role}_{rank}_ns', 'latency', 'lower', 'ns')
      for role in ('read', 'write') for rank in ('p50', 'p95', 'p99', 'p999', 'max')],
    metric('worker_cpu_ns_per_op', 'throughput', 'lower', 'ns/operation', 'worker_cpu_ns', 'operations'),
    metric('worker_voluntary_switches_per_million_ops', 'throughput', 'context', 'switches/million operations',
           'worker_voluntary_switches', 'operations', 1_000_000),
    metric('worker_involuntary_switches_per_million_ops', 'throughput', 'context', 'switches/million operations',
           'worker_involuntary_switches', 'operations', 1_000_000),
    metric('max_start_lag_fraction', 'throughput', 'context', 'fraction', 'max_start_lag_ns', 'phase_ns'),
    metric('finish_spread_fraction', 'throughput', 'context', 'fraction', 'finish_spread_ns', 'phase_ns'),
    metric('process_cpu_per_wall_ns', 'throughput', 'context', 'CPU ns/wall ns', 'phase_cpu_ns', 'phase_ns'),
    metric('store_lifecycle_wall_ns', 'throughput', 'context', 'ns', 'full_lifecycle_ns'),
    metric('store_lifecycle_cpu_ns', 'throughput', 'context', 'ns', 'full_lifecycle_cpu_ns'),
    metric('memory_before_drop_pss_kib', 'throughput', 'context', 'KiB'),
    metric('memory_before_drop_private_dirty_kib', 'throughput', 'context', 'KiB'),
]


def check_audit(audit):
    require(audit['status'] == 'passed' and audit['independent'] is True and
            audit['imported_runner_or_harness'] is False, 'independent numeric audit has not passed')
    require((audit['archived_processes'], audit['total_completed_operations']) == (144, 180_000_000),
            'audit is not the complete frozen C2 panel')
    for name, wanted in (('plan_sha256', PLAN_SHA), ('build_receipt_sha256', BUILD_SHA),
                         ('runner_sha256', RUNNER_SHA), ('audit_source_sha256', AUDITOR_SHA),
                         ('numeric_core_sha256', CORE_SHA), ('binary_sha256', ELF_SHA)):
        require(audit[name] == wanted, 'unreviewed audit binding: ' + name)
    require(audit['protocol']['full_process_advisory_lock_records'] == 144 and
            audit['protocol']['physical_exclusivity_established'] is False,
            'cooperative timing protocol coverage/disclosure differs')


def parse_rows(data, plan):
    reader = csv.DictReader(io.StringIO(data.decode('utf-8'), newline=''))
    require(reader.fieldnames and len(reader.fieldnames) == len(set(reader.fieldnames)), 'bad CSV header')
    rows = list(reader)
    require(len(rows) == len(plan['jobs']) == 144, 'missing/extra C2 summary rows')
    parsed, seen = {}, set()
    identities = ('id', 'case', 'backend', 'phase')
    required = {m['field'] for m in METRICS} | {m['divisor'] for m in METRICS if m['divisor']}
    required |= {'operations', 'completed_reads', 'completed_writes', 'read_samples', 'write_samples'}
    require(required <= set(reader.fieldnames), 'summary is missing required numeric fields')
    for row, job in zip(rows, plan['jobs']):
        require(None not in row and all(row[k] == job[k] for k in identities), 'CSV row/plan order differs')
        require(int(row['repeat']) == job['repeat'] and row['correct'] == 'True', 'repeat/correctness differs')
        key = (job['case'], job['backend'], job['phase'], job['repeat'])
        require(key not in seen, 'duplicated case/backend/pass/repeat')
        seen.add(key)
        out = {k: row[k] for k in identities}
        out.update(repeat=job['repeat'], correct=True)
        for name, value in row.items():
            if name in (*identities, 'repeat', 'correct'):
                continue
            if value == '':
                out[name] = None
            else:
                try:
                    out[name] = int(value)
                except ValueError:
                    out[name] = float(value)
                require(math.isfinite(out[name]), 'nonfinite numeric CSV field: ' + name)
        operations = int(job['args'][4]) * int(job['args'][5])
        reads = operations * int(job['args'][6]) // 100
        require((out['operations'], out['completed_reads'], out['completed_writes']) ==
                (operations, reads, operations - reads), 'summary role totals differ')
        for role, count in (('read', reads), ('write', operations - reads)):
            samples = count if job['phase'] == 'latency' else 0
            require(out[role + '_samples'] == samples, 'summary latency sample count differs')
            for rank in ('p50', 'p95', 'p99', 'p999', 'max'):
                value = out[f'{role}_{rank}_ns']
                admitted = samples >= 100_000 if rank == 'p999' else samples > 0
                require((value is not None) == admitted, 'summary role/quantile admission differs')
        parsed[key] = out
    wanted = {(c['name'], b, p, r) for c in plan['cases'] for b in LABELS
              for p in ('throughput', 'latency') for r in range(3)}
    require(seen == wanted, 'not the full eight-condition/three-control/three-repeat panel')
    return parsed


def get_value(row, spec):
    value = row[spec['field']]
    if value is None:
        role = spec['field'].split('_', 1)[0]
        if role in ('read', 'write') and row[role + '_samples'] == 0:
            return None, 'role_has_no_samples'
        if '_p999_' in spec['field'] and row[role + '_samples'] < 100_000:
            return None, 'p999_not_admitted_under_100000_role_samples'
        return None, 'observed_field_is_null'
    if spec['divisor']:
        denominator = row[spec['divisor']]
        if denominator in (0, None):
            return None, 'normalization_denominator_is_zero_or_null'
        value = value * spec['scale'] / denominator
    return value, None


def complete_stats(values):
    finite = [v for v in values if v is not None]
    complete = len(finite) == len(values) and bool(values)
    return dict(count=len(finite), expected=len(values), complete=complete,
                median=statistics.median(finite) if complete else None,
                min=min(finite) if complete else None, max=max(finite) if complete else None)


def paired_observation(numerator, denominator, direction):
    a, b = numerator['value'], denominator['value']
    observation = dict(repeat=numerator['repeat'], numerator_job=numerator['job'],
                       denominator_job=denominator['job'], numerator=a, denominator=b,
                       ratio=None, delta=None, ratio_unavailable_reason=None, direction=None)
    if a is None or b is None:
        observation['ratio_unavailable_reason'] = dict(numerator=numerator['null_reason'],
                                                      denominator=denominator['null_reason'])
        return observation
    observation['delta'] = a - b
    if b == 0:
        observation['ratio_unavailable_reason'] = 'zero_denominator'
    else:
        ratio = a / b
        if math.isfinite(ratio):
            observation['ratio'] = ratio
        else:
            observation['ratio_unavailable_reason'] = 'nonfinite_ratio'
    if direction != 'context':
        observation['direction'] = ('equal' if a == b else
                                    'better' if (a > b) == (direction == 'higher') else 'worse')
    return observation


def assemble(plan, rows, provenance):
    cases = []
    for case in plan['cases']:
        absolute = {}
        for spec in METRICS:
            variants = {}
            for backend in LABELS:
                observations = []
                for repeat in range(3):
                    row = rows[(case['name'], backend, spec['phase'], repeat)]
                    value, reason = get_value(row, spec)
                    observations.append(dict(repeat=repeat, job=row['id'], value=value, null_reason=reason))
                variants[backend] = dict(observations=observations,
                                         statistics=complete_stats([o['value'] for o in observations]))
            absolute[spec['name']] = variants
        paired = {}
        for numerator, denominator in PAIRS:
            metrics = {}
            for spec in METRICS:
                variants = absolute[spec['name']]
                observations = [paired_observation(a, b, spec['direction']) for a, b in
                                zip(variants[numerator]['observations'], variants[denominator]['observations'])]
                ratio = complete_stats([o['ratio'] for o in observations])
                worse = sum(o['direction'] == 'worse' for o in observations)
                better = sum(o['direction'] == 'better' for o in observations)
                median_worse = None
                if spec['direction'] != 'context' and ratio['complete']:
                    median_worse = ratio['median'] < 1 if spec['direction'] == 'higher' else ratio['median'] > 1
                metrics[spec['name']] = dict(observations=observations, ratio_statistics=ratio,
                                            delta_statistics=complete_stats([o['delta'] for o in observations]),
                                            worse_count=worse, better_count=better,
                                            equal_count=sum(o['direction'] == 'equal' for o in observations),
                                            missing_value_pairs=sum(o['delta'] is None for o in observations),
                                            mixed_directions=worse > 0 and better > 0,
                                            median_ratio_worse=median_worse)
            paired[f'{LABELS[numerator]}/{LABELS[denominator]}'] = dict(
                numerator_backend=numerator, denominator_backend=denominator, metrics=metrics)
        cases.append(dict(name=case['name'], workload=case, absolute=absolute, paired=paired))
    return dict(schema=1, generated_utc=datetime.now(timezone.utc).isoformat(),
                provenance=provenance, labels=LABELS, metric_definitions=METRICS,
                method=dict(repeats=3, paired_by=['case', 'pass', 'repeat'],
                            ratios='numerator/denominator computed directly for each paired repeat',
                            centers='median of the three direct paired ratios; never product of medians',
                            ranges='minimum and maximum across the three repeats; not confidence intervals',
                            aggregation='no pooling across conditions, passes, roles or percentile distributions',
                            zero_or_missing='null with reason; all raw operands and finite deltas retained',
                            incomplete_ratio='no median/range unless all three ratios are defined',
                            adverse='all directional changes retained; no significance or winner declaration'),
                scope=dict(lifecycle='Store construction through Store Drop; includes preload, warmup, worker lifecycle, validation and pre-Drop memory observation',
                           lifecycle_excludes='pre-generated keys/expected/byte fixture buffers and post-Drop histogram aggregation/JSON output',
                           memory='snapshots include fixtures and latency vectors',
                           c1='retirement control in this same C2 ELF/panel; not the observational original C1 campaign',
                           timing='closed-loop service time; throughput and latency measured in separate processes',
                           lock='cooperative full-process advisory flock; physical host exclusivity not established',
                           causal_limit='CPU and scheduling observations do not measure cache-coherence traffic or pure lock waiting'),
                cases=cases)


def fmt(stats, scale=1):
    if not stats['complete']:
        return 'n/a'
    values = [stats[k] / scale for k in ('median', 'min', 'max')]
    return f'{values[0]:.4g} [{values[1]:.4g}, {values[2]:.4g}]'


def markdown(result):
    lines = ['# C2 complete paired measurements', '',
             'F7 is the inherited complete Baseline; C1 is the retirement-only control; C2 adds reverse guard release on the admitted normal paths. All three come from the same frozen ELF and the same complete 144-process panel. Original observational C1 results are not mixed into these comparisons.', '',
             'Each cell is **median [minimum, maximum] across three repeats**. These ranges are descriptive, not confidence intervals. Every ratio uses matching condition, pass and repeat directly; a ratio of medians or a product of median ratios is not substituted. No cross-condition winner is declared.', '',
             'Throughput and CPU come from the throughput pass. Role tails come from the separate instrumented latency pass. Empty roles and P99.9 with fewer than 100,000 role samples remain unavailable.', '',
             '## Absolute throughput and CPU', '',
             '| Condition | Variant | Mops/s ↑ | Process CPU ns/op ↓ |',
             '|---|---|---:|---:|']
    for case in result['cases']:
        for backend, label in LABELS.items():
            a = case['absolute']
            lines.append(f"| {case['name']} | {label} | {fmt(a['throughput_ops_per_s'][backend]['statistics'], 1_000_000)} | {fmt(a['process_cpu_ns_per_op'][backend]['statistics'])} |")
    lines += ['', '## Absolute role tails', '',
              '| Condition | Variant | Read P99 µs ↓ | Read P99.9 µs ↓ | Write P99 µs ↓ | Write P99.9 µs ↓ |',
              '|---|---|---:|---:|---:|---:|']
    for case in result['cases']:
        for backend, label in LABELS.items():
            cells = [fmt(case['absolute'][m][backend]['statistics'], 1000) for m in PRIMARY[2:]]
            lines.append('| ' + ' | '.join([case['name'], label, *cells]) + ' |')
    lines += ['', '## Direct paired ratios', '',
              'All ratios are the named numerator divided by the named denominator. Above 1 favors throughput; below 1 favors CPU and tails.', '',
              '| Condition | Ratio | Throughput ↑ | CPU/op ↓ | Read P99 ↓ | Read P99.9 ↓ | Write P99 ↓ | Write P99.9 ↓ |',
              '|---|---|---:|---:|---:|---:|---:|---:|']
    for case in result['cases']:
        for name, pair in case['paired'].items():
            cells = [fmt(pair['metrics'][m]['ratio_statistics']) for m in PRIMARY]
            lines.append('| ' + ' | '.join([case['name'], name, *cells]) + ' |')
    lines += ['', '## Adverse and mixed repeats', '',
              'Every condition/comparison appears below. Counts identify numerically worse repeats among three; they are not statistical significance. “Median worse” refers only to the median direct ratio. JSON retains all repeat operands, deltas, ratios and missing-value reasons, including auxiliary metrics.', '',
              '| Condition | Comparison | Primary metrics with any worse repeat |', '|---|---|---|']
    labels = dict(zip(PRIMARY, ('throughput', 'CPU/op', 'read P99', 'read P99.9', 'write P99', 'write P99.9')))
    for case in result['cases']:
        for name, pair in case['paired'].items():
            adverse = []
            for m in PRIMARY:
                stats = pair['metrics'][m]
                if stats['worse_count']:
                    notes = []
                    if stats['mixed_directions']:
                        notes.append('mixed')
                    if stats['median_ratio_worse']:
                        notes.append('median worse')
                    suffix = ' (' + ', '.join(notes) + ')' if notes else ''
                    adverse.append(f"{labels[m]} {stats['worse_count']}/3{suffix}")
            lines.append(f"| {case['name']} | {name} | {'; '.join(adverse) if adverse else 'None observed'} |")
    lines += ['', '## Scope and evidence', '',
              'Store lifecycle spans construction through Store Drop, including preload, warmup, worker lifecycle, validation and pre-Drop memory observation. It excludes pre-generated keys/expected/byte fixture buffers and post-Drop histogram aggregation/JSON output. Memory snapshots still include fixtures and latency vectors.', '',
              'The common advisory flock coordinates participating processes; it does not establish physical host exclusivity. These closed-loop service-time tails do not establish an offered-load SLO. CPU and scheduling counters do not directly measure cache-coherence traffic or pure lock waiting. Fixed adjacent shard-pair transactions do not establish behavior for arbitrary partially overlapping transaction sets.', '',
              'The JSON contains exact source CSV numbers, all paired repeats, auxiliary CPU/scheduling/lifecycle/memory observations, and hashes of the passed audit, campaign receipt and summary. Full exact histograms remain in the independently audited archive; this script never reads or alters them.', '',
              '```json', json.dumps(result['provenance'], indent=2, sort_keys=True), '```', '']
    return '\n'.join(lines)


def load_inputs(args):
    plan_bytes = args.plan.read_bytes()
    require(sha(plan_bytes) == PLAN_SHA, 'not the reviewed frozen C2 plan')
    plan = json.loads(plan_bytes)
    audit_bytes = args.audit.read_bytes()
    audit = json.loads(audit_bytes)
    check_audit(audit)
    require(sha((HERE.parent / 'audit/audit_locked_c2.py').read_bytes()) == AUDITOR_SHA,
            'reviewed independent auditor changed')
    require(sha((HERE.parent / 'audit/audit_campaign.py').read_bytes()) == CORE_SHA,
            'frozen independent numeric core changed')
    receipt_bytes = (args.campaign / 'receipt.json').read_bytes()
    require(sha(receipt_bytes) == audit['campaign_receipt_sha256'], 'campaign receipt changed since audit')
    receipt = json.loads(receipt_bytes)
    require(receipt['complete'] is True and receipt['failures'] == [] and
            receipt['expected'] == receipt['completed'] == 144 and
            receipt['completed_ids'] == [j['id'] for j in plan['jobs']], 'campaign is not complete')
    # This is deliberately after the completed-panel and passed-audit gates.
    summary_bytes = (args.campaign / 'summary.csv').read_bytes()
    require(sha(summary_bytes) == audit['summary_sha256'] == receipt['summary_sha256'],
            'summary CSV differs from independently audited bytes')
    rows = parse_rows(summary_bytes, plan)
    provenance = dict(plan_sha256=PLAN_SHA, build_receipt_sha256=BUILD_SHA, binary_sha256=ELF_SHA,
                      runner_sha256=RUNNER_SHA, independent_auditor_sha256=AUDITOR_SHA,
                      numeric_core_sha256=CORE_SHA, independent_audit_sha256=sha(audit_bytes),
                      campaign_receipt_sha256=sha(receipt_bytes), summary_csv_sha256=sha(summary_bytes),
                      archive_sha256=audit['archive_sha256'], raw_sha256=audit['raw_sha256'],
                      summarizer_sha256=sha(Path(__file__).read_bytes()),
                      complete_processes=144, total_completed_operations=180_000_000,
                      formal_archive_or_histograms_read_by_summarizer=False)
    return plan, rows, provenance


def self_test(plan_path):
    plan_bytes = plan_path.read_bytes()
    require(sha(plan_bytes) == PLAN_SHA, 'self-test needs the frozen plan, not results')
    plan = json.loads(plan_bytes)
    rows = []
    custom = {'baseline': [100, 10000, 1000], 'retirement': [200, 3000, 4000],
              'candidate': [600, 6000, 1000]}
    for job in plan['jobs']:
        ops = int(job['args'][4]) * int(job['args'][5])
        reads = ops * int(job['args'][6]) // 100
        row = {k: job[k] for k in ('id', 'case', 'backend', 'phase', 'repeat')}
        row.update(correct=True, operations=ops, completed_reads=reads, completed_writes=ops - reads,
                   ops_per_s=custom[job['backend']][job['repeat']], phase_cpu_ns_per_op=100,
                   phase_cpu_ns=ops * 100, phase_ns=ops * 1_000_000_000 // custom[job['backend']][job['repeat']],
                   worker_cpu_ns=ops * 90, worker_voluntary_switches=0, worker_involuntary_switches=2,
                   max_start_lag_ns=100, finish_spread_ns=200, full_lifecycle_ns=100_000_000_000_000,
                   full_lifecycle_cpu_ns=ops * 150, memory_before_drop_pss_kib=1024,
                   memory_before_drop_private_dirty_kib=512)
        for role, count in (('read', reads), ('write', ops - reads)):
            n = count if job['phase'] == 'latency' else 0
            row[role + '_samples'] = n
            for rank, value in (('p50', 20), ('p95', 40), ('p99', 80), ('p999', 160), ('max', 320)):
                row[f'{role}_{rank}_ns'] = value if (n >= 100_000 if rank == 'p999' else n > 0) else None
        rows.append(row)

    def encoded(records):
        stream = io.StringIO(newline='')
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(records)
        return stream.getvalue().encode()

    parsed = parse_rows(encoded(rows), plan)
    summary = assemble(plan, parsed, dict(synthetic_only=True))
    first = summary['cases'][0]
    ratios = [first['paired'][pair]['metrics']['throughput_ops_per_s']['ratio_statistics']['median']
              for pair in ('C1/F7', 'C2/C1', 'C2/F7')]
    require(ratios == [2, 2, 1], 'direct paired medians must not be multiplied (2*2 != 1)')
    require(first['absolute']['read_p999_ns']['baseline']['statistics']['median'] is None,
            'absent read role became zero or a percentile')
    p999 = next(m for m in METRICS if m['name'] == 'read_p999_ns')
    require(get_value({'read_p999_ns': None, 'read_samples': 99_999}, p999) ==
            (None, 'p999_not_admitted_under_100000_role_samples'), 'underpowered P99.9 was admitted')
    zero = first['paired']['C1/F7']['metrics']['worker_voluntary_switches_per_million_ops']
    require(zero['ratio_statistics']['median'] is None and
            all(o['ratio_unavailable_reason'] == 'zero_denominator' and o['delta'] == 0
                for o in zero['observations']), 'zero-denominator ratio was fabricated')
    mixed = first['paired']['C2/F7']['metrics']['throughput_ops_per_s']
    require((mixed['worse_count'], mixed['better_count'], mixed['equal_count'], mixed['mixed_directions']) ==
            (1, 1, 1, True), 'adverse and mixed repeats were lost')
    for broken in (rows[:-1], [*rows[:-1], rows[0]]):
        try:
            parse_rows(encoded(broken), plan)
        except ValueError:
            pass
        else:
            raise ValueError('incomplete/duplicated synthetic panel was admitted')
    try:
        check_audit({'status': 'pending'})
    except ValueError:
        pass
    else:
        raise ValueError('unpassed audit was admitted')
    json.dumps(summary, allow_nan=False)
    markdown(summary)
    print(json.dumps(dict(status='passed', formal_measurement_data_read=False, synthetic_rows=len(rows),
                          direct_paired_medians=ratios, checks=['direct ratios', 'empty role',
                          'P99.9 sample admission', 'zero denominator', 'mixed adverse repeats',
                          'complete grid', 'unpassed audit rejected', 'JSON and Markdown']),
                     sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plan', type=Path, default=HERE.parent / 'unlock-order/PLAN.json')
    parser.add_argument('--campaign', type=Path)
    parser.add_argument('--audit', type=Path)
    parser.add_argument('--output', type=Path, help='New output directory; never overwritten')
    parser.add_argument('--self-test', action='store_true')
    args = parser.parse_args()
    try:
        if args.self_test:
            require(not any((args.campaign, args.audit, args.output)), 'self-test accepts no result inputs')
            self_test(args.plan)
            return
        require(all((args.campaign, args.audit, args.output)), '--campaign, --audit and --output are required')
        plan, rows, provenance = load_inputs(args)
        result = assemble(plan, rows, provenance)
        payload = json.dumps(result, indent=2, sort_keys=True, allow_nan=False) + '\n'
        report = markdown(result)
        args.output.mkdir(parents=True, exist_ok=False)
        for name, content in (('summary.json', payload), ('SUMMARY.md', report)):
            with (args.output / name).open('x', encoding='utf-8') as handle:
                handle.write(content)
        print(json.dumps(dict(status='summarized', output=str(args.output.resolve()), cases=len(result['cases']),
                              comparisons=len(result['cases']) * len(PAIRS),
                              summary_json_sha256=sha(payload.encode()), markdown_sha256=sha(report.encode())),
                         sort_keys=True))
    except (OSError, KeyError, TypeError, ValueError, csv.Error) as error:
        print(json.dumps(dict(status='failed', error=str(error)), sort_keys=True), file=sys.stderr)
        raise SystemExit(1)


if __name__ == '__main__':
    main()
