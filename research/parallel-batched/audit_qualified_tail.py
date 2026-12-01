#!/usr/bin/env python3
"""Audit a completed 57-process tail characterization; never execute an engine.

Structural receipt checks reuse the frozen verifier. Role populations, exact
integer quantile ranks, CPU denominators, memory maxima and all paired ratios
are independently reconstructed. The failed throughput-screen decision is not
re-evaluated using clocked throughput.
"""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import fcntl
import json
from pathlib import Path
import statistics
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from audit_adjacent import PERIODS, ROLES, metric, near, read, reconstruct_pairs, require, sha, stats
from verify import validate

QUANTILES = [('p95_ns', 95, 100), ('p99_ns', 99, 100), ('p999_ns', 999, 1000)]


def inspect_populations(raw, identity):
    counts = Counter()
    for worker in raw['workers']:
        period = PERIODS[raw['config']['work']]
        observed = Counter(period[(i + worker['worker_id']) % len(period)] for i in range(worker['actual_operations']))
        require(worker['roles'] == [observed[i] for i in range(3)], 'independent worker-role population')
        counts.update(observed)
    require(sum(counts.values()) == raw['operations'], 'independent actual operation total')
    n = raw['operations']
    near(raw['cpu_ns_op'], (raw['process_cpu_after_ns'] - raw['process_cpu_before_ns']) / n, 'independent process CPU/op')
    near(raw['worker_cpu_ns_op'], sum(w['thread_cpu_ns'] for w in raw['workers']) / n, 'independent worker CPU/op')
    near(raw['ops_s'], n * 1e9 / max(w['end_ns'] for w in raw['workers']), 'independent last-completion throughput')
    for key in ('rss_kib', 'pss_kib'):
        samples = [s[key] for s in raw['memory_samples'] if s[key] is not None]
        require(raw['sampled_peak'][key] == (max(samples) if samples else None), 'independent sampled memory peak')
        require(raw['memory_after'][key] == raw['memory_samples'][-1][key], 'independent memory endpoint')
    populations = []
    for role_id, role_name in enumerate(ROLES):
        role = raw['roles'][role_name]
        require(role['operations'] == counts[role_id], 'role ledger matches independent population')
        for boundary in ('request', 'api'):
            hist = role[boundary]
            require(hist['samples'] == counts[role_id] == sum(bucket[1] for bucket in hist['buckets']), 'histogram denominator')
            if not counts[role_id]:
                require(not hist['buckets'] and all(hist[q] is None for q, _, _ in QUANTILES), 'inactive role is not a latency population')
                continue
            require(hist['samples'] >= 100000 and hist['p999_min_samples'] == 100000, 'each active boundary has its own 100k gate')
            previous = -1
            for upper, observations in hist['buckets']:
                require(upper > previous and observations > 0, 'ordered positive histogram buckets')
                previous = upper
            proof = {}
            for label, numerator, denominator in QUANTILES:
                rank = (numerator * hist['samples'] + denominator - 1) // denominator
                cumulative = 0
                for index, (upper, observations) in enumerate(hist['buckets']):
                    before = cumulative
                    cumulative += observations
                    if cumulative >= rank:
                        require(before < rank <= cumulative and hist[label] == upper, 'independent exact integer percentile rank')
                        proof[label] = dict(samples=hist['samples'], integer_rank=rank, selected_bucket_index=index,
                            cumulative_before=before, cumulative_through=cumulative, upper_ns=upper)
                        break
                require(label in proof, 'rank covered by retained buckets')
            populations.append(dict(**identity, role=role_name, boundary=boundary, samples=hist['samples'], ranks=proof))
    return populations


def audit(directory, screen_directory, report_path):
    plan = read(directory / 'plan.json')
    builds = read(directory / 'builds.json')
    screen_builds = read(screen_directory / 'builds.json')
    original_screen = read(screen_directory / 'independent-audit.json')
    require(original_screen['primary_gate']['preregistered_local_adoption_gate_passed'] is False, 'failed uninstrumented gate remains the premise')
    require(plan['options']['passes'] == ['latency'] and plan['options']['repetitions'] == 3 and plan['options']['minimum_samples'] >= 100000, 'separate frozen qualified latency pass')
    require(len(plan['cases']) == 5 and len(plan['specs']) == 57, 'complete five-case plan')
    require(set(builds) == set(screen_builds) == {'base', 's3', 's4', 'kevy'}, 'complete frozen variant set')
    require(sha(HERE / 'verify.py') == plan['source_sha256']['verify.py'], 'shared structural verifier is the frozen version')
    require(read(directory / 'execution-start.json')['plan_sha256'] == sha(directory / 'plan.json'), 'exclusive execution marker')
    for label, build in builds.items():
        require(build['binary_sha256'] == screen_builds[label]['binary_sha256'], 'same frozen ELF as screen')
        require(build['rustc'] == screen_builds[label]['rustc'] and build['build_environment'] == screen_builds[label]['build_environment'], 'same compiler/build environment')
        for name in ('main.rs', 'Cargo.toml', 'Cargo.lock'):
            require(build['source_files']['research/parallel-batched/' + name] == plan['source_sha256'][name], 'frozen common harness')
    for name in ('adjacent.py', 'run.py', 'verify.py'):
        require(sha(directory / ('source-' + name)) == plan['source_sha256'][name], 'archived controller hash')
    receipts = read(directory / 'build-receipt-hashes.json')
    rows = [json.loads(line) for line in (directory / 'rows.jsonl').read_text().splitlines()]
    require(len(rows) == len(plan['specs']) == 57, 'all 57 raw rows present')
    provenance = {name: sha(directory / name) for name in ('plan.json', 'builds.json', 'build-receipt-hashes.json', 'rows.jsonl', 'pairs.json', 'verification.json')}
    processes, populations = [], []
    previous_end = None
    for row, spec in zip(rows, plan['specs']):
        require(all(row[k] == value for k, value in spec.items()), 'row/planned identity')
        path = directory / (row['id'] + '.json')
        receipt = read(path)
        require(receipt['spec'] == spec and receipt['status'] == 'ok' and receipt['returncode'] == 0, 'successful original receipt')
        require(receipt['binary_sha256'] == builds[spec['variant']]['binary_sha256'] and receipt['variant_build_receipt'] == receipts[spec['variant']], 'frozen variant identity')
        require(receipt['argv'][0] == builds[spec['variant']]['binary'], 'correct executable selected')
        require(previous_end is None or previous_end <= receipt['start_utc_ns'], 'sequential measured processes')
        require(receipt['start_utc_ns'] <= receipt['end_utc_ns'], 'UTC receipt ordering')
        previous_end = receipt['end_utc_ns']
        raw = json.loads(receipt['stdout'])
        require(all(row[k] == value for k, value in raw.items()), 'row matches original stdout')
        config = raw['config']
        expected = dict(engine=spec['engine'], work=spec['work'], threads=spec['threads'], payload=spec['payload'],
            **{'pass': 'latency'}, operations_per_thread=spec['operations_per_thread'], keys=plan['options']['keys'],
            shards=plan['options']['shards'], cpus=plan['options']['cpus'], seed=spec['seed'],
            directory=str(directory / 'data' / spec['id']))
        require(all(config[k] == value for k, value in expected.items()), 'exact measured configuration')
        structural = validate(raw)
        identity = {key: spec[key] for key in ('id', 'variant', 'work', 'threads', 'payload', 'rep')}
        own_populations = inspect_populations(raw, identity)
        require(structural['qualified_populations'] == len(own_populations), 'structural/independent population count')
        populations.extend(own_populations)
        amounts = [w['actual_operations'] for w in raw['workers']]
        processes.append(dict(**identity, **structural, actual_worker_operations=amounts,
            worker_weights=[n / raw['operations'] for n in amounts], max_min_worker_operations=max(amounts) / min(amounts),
            common_stop_drain_fraction=raw['stop']['common_stop_drain_fraction']))
        provenance[path.name] = sha(path)
    require(len(populations) == 198 and sum(x['qualified_populations'] for x in processes) == 198, 'all 198 qualified role/boundary populations')
    stored_reviews = read(directory / 'verification.json')
    expected_reviews = [{k: x[k] for k in ('id', 'variant', 'passed', 'operations', 'memory_samples', 'qualified_populations')} for x in processes]
    require(stored_reviews == expected_reviews, 'per-process producer verification')
    comparisons = reconstruct_pairs(rows)
    require(len(comparisons) == 27 and comparisons == read(directory / 'pairs.json'), 'independent paired ratios across all metrics')
    by_pair = {(p['work'], p['threads'], p['payload'], p['ratio']): p['metrics'] for p in comparisons}
    cells = []
    guards = []
    for case in plan['cases']:
        subset = [r for r in rows if all(r[k] == case[k] for k in ('work', 'threads', 'payload'))]
        variants = {}
        for label in ('base', 's3', 's4', 'kevy'):
            group = sorted([r for r in subset if r['variant'] == label], key=lambda r: r['rep'])
            if not group:
                continue
            roles = {}
            for name in ROLES:
                if not group[0]['roles'][name]['operations']:
                    continue
                roles[name] = {boundary: {q: stats([r['roles'][name][boundary][q] for r in group]) for q, _, _ in QUANTILES} | 
                    dict(samples=stats([r['roles'][name][boundary]['samples'] for r in group])) for boundary in ('request', 'api')}
            variants[label] = dict(roles=roles, metrics={name: stats([metric(r, name) for r in group]) for name in (
                'operations', 'ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'sampled_peak.rss_kib', 'sampled_peak.pss_kib',
                'memory_before.rss_kib', 'memory_before.pss_kib', 'memory_after.rss_kib', 'memory_after.pss_kib')})
        paired = {ratio: by_pair[(case['work'], case['threads'], case['payload'], ratio)] for ratio in ('s3/base', 's4/base', 's4/s3', 's3/kevy', 's4/kevy', 'base/kevy')
                  if (case['work'], case['threads'], case['payload'], ratio) in by_pair}
        for name in variants['s4']['roles']:
            for boundary in ('request', 'api'):
                for q, _, _ in QUANTILES:
                    m = paired['s4/base'][f'roles.{name}.{boundary}.{q}']
                    guards.append(dict(**case, role=name, boundary=boundary, quantile=q, s4_over_base=m,
                        all_three_above_1_10=all(value > 1.10 for value in m['per_rep'])))
        cells.append(dict(**case, variants=variants, comparisons=paired))
    result = dict(schema='independent-qualified-tail-audit-v1', reviewed_utc=datetime.now(timezone.utc).isoformat(),
        passed=True, processes=57, qualified_role_boundary_populations=198, paired_cells=27,
        operations=sum(x['operations'] for x in processes), memory_samples=sum(x['memory_samples'] for x in processes),
        minimum_qualified_samples=min(p['samples'] for p in populations), maximum_qualified_samples=max(p['samples'] for p in populations),
        performance_runs_added=0, input_sha256=provenance, auditor_sha256=sha(Path(__file__)),
        independent_pair_helper_sha256=sha(HERE / 'audit_adjacent.py'), shared_structural_verifier_sha256=sha(HERE / 'verify.py'),
        independent_quantile_method='ceil(n * numerator / denominator) computed with integer arithmetic; first retained bucket covering that exact rank',
        population_interpretation='198 role x request/API-boundary populations in 57 processes; not 198 independent experiments. Every repetition qualifies separately; no pooling.',
        uninstrumented_screen_source=str(screen_directory / 'independent-audit.json'),
        uninstrumented_screen_sha256=sha(screen_directory / 'independent-audit.json'),
        adoption_decision_unchanged='S4 failed the preregistered uninstrumented primary throughput/CPU gate. These clocked results characterize behavior and do not reopen adoption or parameter search.',
        processes_detail=processes, populations_detail=populations, cells_detail=cells,
        comparisons=comparisons, observed_tail_guard_crossings=[g for g in guards if g['all_three_above_1_10']], all_tail_guards=guards)
    (directory / 'independent-audit.json').write_text(json.dumps(result, indent=2, ensure_ascii=False, allow_nan=False) + '\n')
    report_path.write_text(render_report(result))
    print(json.dumps(dict(passed=True, processes=57, qualified_populations=198, operations=result['operations'],
        minimum_role_boundary_samples=result['minimum_qualified_samples'], memory_samples=result['memory_samples'],
        tail_guards_crossed=len(result['observed_tail_guard_crossings']), report=str(report_path), adoption_decision_unchanged=True)))


def render_report(audit):
    interval = lambda m: f'{m["median"]:.3f} [{m["minimum"]:.3f}, {m["maximum"]:.3f}]'
    absolute = lambda m: f'{m["median"]/1000:.3f} [{m["minimum"]/1000:.3f}, {m["maximum"]/1000:.3f}]'
    lines = ['# Independent audit: qualified tail characterization', '',
        '**The failed S4 uninstrumented adoption decision remains unchanged.** This separate clocked experiment characterizes tail latency and resource scope; '
        'its throughput and CPU numbers are not a replacement screen and do not authorize more threshold searches.', '',
        f'Reviewed {audit["reviewed_utc"]}. **57/57 original receipts and all 198 active role × request/API-boundary populations pass.** '
        f'Every population has at least {audit["minimum_qualified_samples"]:,} observations within its own process; '
        f'the largest has {audit["maximum_qualified_samples"]:,}. Verified {audit["operations"]:,} actual requests and {audit["memory_samples"]:,} memory samples. '
        'No performance run was added.', '',
        'Quantile ranks were recomputed independently with exact integer arithmetic: ceil(95n/100), ceil(99n/100), ceil(999n/1000). '
        'Every retained histogram sums to the separately reconstructed role population. The recorded upper bucket boundary covers the exact rank. '
        '198 populations are not 198 independent trials: request and API observations share requests, and there are three paired process repetitions per case.', '',
        '## Request latency ratios', '',
        'Entries are paired median [minimum, maximum]. Ratios below 1 are favorable; values are not pooled across repetitions.', '',
        '| Work | Callers | B | Role | S4/base P95 | S4/base P99 | S4/base P99.9 | S4/S3 P99.9 |',
        '|---|---:|---:|---|---|---|---|---|']
    for cell in audit['cells_detail']:
        for role in cell['variants']['s4']['roles']:
            values = [interval(cell['comparisons']['s4/base'][f'roles.{role}.request.{q}']) for q, _, _ in QUANTILES]
            values.append(interval(cell['comparisons']['s4/s3'][f'roles.{role}.request.p999_ns']))
            lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | {role} | ' + ' | '.join(values) + ' |')
    lines += ['', '## API latency ratios', '',
        '| Work | Callers | B | Role | S4/base P95 | S4/base P99 | S4/base P99.9 | S4/S3 P99.9 |',
        '|---|---:|---:|---|---|---|---|---|']
    for cell in audit['cells_detail']:
        for role in cell['variants']['s4']['roles']:
            values = [interval(cell['comparisons']['s4/base'][f'roles.{role}.api.{q}']) for q, _, _ in QUANTILES]
            values.append(interval(cell['comparisons']['s4/s3'][f'roles.{role}.api.p999_ns']))
            lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | {role} | ' + ' | '.join(values) + ' |')
    lines += ['', '## Observed three-round tail guards', '',
        'A listed guard has S4/original-baseline >1.10 in every one of the three qualified process repetitions. '
        'This is the recorded guard condition, not an independent multiple-testing significance claim.', '',
        '| Work | Callers | B | Role | Boundary | Quantile | S4/base, repetitions 0/1/2 |', '|---|---:|---:|---|---|---|---|']
    for g in audit['observed_tail_guard_crossings']:
        lines.append(f'| {g["work"]} | {g["threads"]} | {g["payload"]} | {g["role"]} | {g["boundary"]} | {g["quantile"]} | ' +
                     ', '.join(f'{x:.4f}' for x in g['s4_over_base']['per_rep']) + ' |')
    if not audit['observed_tail_guard_crossings']:
        lines.append('| — | — | — | — | — | — | No three-round crossing in this cohort |')
    for boundary in ('request', 'api'):
        lines += ['', f'## Complete {boundary} comparisons against baseline and Kevy', '',
            'All entries are the median [minimum, maximum] of the three within-repetition ratios. '
            'The original baseline is af3f425; unavailable equivalent Kevy cross-shard transaction comparisons are omitted.', '',
            '| Work | Callers | B | Role | Comparison | P95 ratio | P99 ratio | P99.9 ratio |',
            '|---|---:|---:|---|---|---|---|---|']
        for cell in audit['cells_detail']:
            for role in cell['variants']['s4']['roles']:
                for comparison in ('s3/base', 's4/base', 's3/kevy', 's4/kevy'):
                    if comparison not in cell['comparisons']:
                        continue
                    values = [interval(cell['comparisons'][comparison][f'roles.{role}.{boundary}.{q}']) for q, _, _ in QUANTILES]
                    lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | {role} | {comparison} | ' + ' | '.join(values) + ' |')
    for boundary in ('request', 'api'):
        lines += ['', f'## Absolute {boundary} latency (µs)', '',
            'Each entry is the median [minimum, maximum] of the three process quantiles; every process qualifies separately.', '',
            '| Work | Callers | B | Variant | Role | P95 | P99 | P99.9 |', '|---|---:|---:|---|---|---|---|---|']
        for cell in audit['cells_detail']:
            for label, variant in cell['variants'].items():
                for role, boundaries in variant['roles'].items():
                    values = [absolute(boundaries[boundary][q]) for q, _, _ in QUANTILES]
                    lines.append(f'| {cell["work"]} | {cell["threads"]} | {cell["payload"]} | {label} | {role} | ' + ' | '.join(values) + ' |')
    lines += ['', '## Scope and interpretation', '',
        'The same frozen baseline/S3/S4/Kevy ELFs and common harness were used. Kevy mixed_tx remains omitted because equivalent durable cross-shard crash atomicity '
        'is not asserted. Original stdout, role counts, CPU denominators, memory maxima, build identities and all 27 paired cells were checked.', '',
        'Request latency includes request selection/generation plus the public API adapter. API latency excludes shared request-buffer generation while retaining '
        'required ownership clones, callbacks and Drop. Histogram boundaries are quantized retained bucket upper values. A 100k minimum qualifies the empirical P99.9 '
        'under the declared sample rule; it does not establish a universal tail distribution or a confidence interval under correlated closed-loop requests.', '',
        'Every caller reaches its derived minimum quota and keeps issuing actual work until the common stop; each aggregate active role in each process '
        'has at least 100k samples. Faster callers contribute more samples. '
        'The JSON keeps actual worker counts and weights; no equal-caller reweighting or cross-repetition pooling was used. RandomState shard routing and '
        'guest device/scheduling variation remain limits on causal attribution.', '',
        'Process CPU/op here includes per-request clocks, histogram work and resource sampling. RSS/PSS are KiB and their peaks are sampled during the measured CPU window; '
        'preload and clean recovery are outside that window. Endpoint values and original samples remain available. These clocked metrics describe this pass and '
        'cannot reverse the separately failed uninstrumented screen.', '',
        'The two-caller S4 gate has admission waiting even without a timer. A queued singleton can retain shard locks while waiting for an active unrelated sync. '
        'These observations characterize the corresponding tail risk; they do not assign a measured fraction of any percentile specifically to that causal path.', '',
        'Evidence: `results/qualified-tail/independent-audit.json` records all 198 exact rank proofs, the 57 original receipt hashes, per-process weights/resources '
        'and all per-round latency ratios. The independent uninstrumented decision remains recorded in `results/adjacent-screen/independent-audit.json`.', '']
    return '\n'.join(lines)


def main():
    root = HERE.parents[2]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--directory', type=Path, default=root / 'results/qualified-tail')
    parser.add_argument('--screen-directory', type=Path, default=root / 'results/adjacent-screen')
    parser.add_argument('--report', type=Path, default=HERE / 'AUDIT_QUALIFIED_TAIL.md')
    parser.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = parser.parse_args()
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        audit(args.directory.resolve(), args.screen_directory.resolve(), args.report.resolve())


if __name__ == '__main__':
    main()
