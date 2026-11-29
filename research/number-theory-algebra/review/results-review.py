#!/usr/bin/env python3
"""Independent arithmetic/coverage audit of existing diagnostic data.

Reads committed evidence and, when available, the recorded or explicitly supplied
binary. Emits review JSON to stdout or --output. Does not invoke the benchmark,
compiler, production summarizer, or git. All medians and operation rates are
reconstructed with exact rational arithmetic before the stored summaries are
read. Checksums are recomputed from the mathematical trace.
"""

import argparse
import csv
import hashlib
import itertools
import json
import math
from collections import Counter, defaultdict
from datetime import datetime
from fractions import Fraction
from pathlib import Path

STUDY = Path('research/number-theory-algebra')
BACKENDS = ('scalar', 'swar', 'residue_swar', 'hashbrown', 'polynomial',
            'guarded_polynomial', 'selected_polynomial')
SEEDS = (11, 23, 37, 53, 71)
PAGES = (1, 4096)
OCCUPANCIES = (1, 2, 4, 8)
MODES = ('uniform', 'residue_collision')
PHASES = ('construction', 'hit', 'miss', 'mixed', 'dependent_hit',
          'overwrite', 'rotate', 'drop')
CONTROLS = ('scalar', 'swar', 'residue_swar', 'hashbrown', 'guarded_polynomial')
EXPECTED_PAGE_BYTES = dict(scalar=264, swar=272, residue_swar=272, hashbrown=448,
                           polynomial=296, guarded_polynomial=296,
                           selected_polynomial=312)
MASK64 = (1 << 64) - 1
ABSENT = 0x6b19485df03128ac


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_csv(folder, name):
    with (folder / name).open(newline='') as source:
        return list(csv.DictReader(source))


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, help='Repository root; otherwise discover from the checker location or current directory.')
    parser.add_argument('--binary', type=Path, help='Existing binary to hash instead of the historical path in environment.json; never executed.')
    parser.add_argument('--output', type=Path, help='Write full JSON to this path instead of stdout.')
    args = parser.parse_args()
    if not __debug__:
        parser.error('Assertions are required: run Python without -O or PYTHONOPTIMIZE.')
    if args.repo is not None:
        candidates = [args.repo.resolve()]
    else:
        location = Path(__file__).resolve().parent
        current = Path.cwd().resolve()
        candidates = [location, *location.parents, current, *current.parents]
    repo = next((p for p in candidates if
                 (p / STUDY / 'results/diagnostic-01/environment.json').is_file()
                 and (p / STUDY / 'review/harness-review-hashes.json').is_file()), None)
    if repo is None:
        parser.error('Cannot find committed diagnostic-01 evidence and review/harness-review-hashes.json; supply --repo PATH.')
    if args.binary is not None and not args.binary.is_file():
        parser.error('--binary must identify an existing file; omit it to permit an unavailable historical binary.')
    return args, repo


def midpoint(values):
    ordered = sorted(values)
    n = len(ordered)
    assert n
    if n & 1:
        return ordered[n // 2]
    return (ordered[n // 2 - 1] + ordered[n // 2]) / 2


def stats(values):
    center = midpoint(values)
    return dict(median=center, minimum=min(values), maximum=max(values),
                mad=midpoint([abs(x - center) for x in values]))


def close(actual, exact):
    assert math.isclose(float(actual), float(exact), rel_tol=1e-12, abs_tol=1e-9), (actual, exact)


def scramble(x):
    # The generator specification, evaluated independently in Python integers.
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9 & MASK64
    x = (x ^ (x >> 27)) * 0x94d049bb133111eb & MASK64
    return x ^ (x >> 31)


def trace_checksums(seed, total, reads, rotations):
    """Use complete-cycle sums for reads; replay value updates without pages."""
    assert reads % (2 * total) == 0
    all_values_sum = total * (total - 1) // 2
    positive = (reads // total * all_values_sum) & MASK64
    mixed = (reads // (2 * total) * (all_values_sum + total * ABSENT)) & MASK64
    stride = (scramble((seed + 7) & MASK64) | 1) % total
    values = [(i + stride) % total for i in range(total)]
    overwrite_digest = 0
    for step in range(min(reads, 65536)):
        index = step * stride % total
        old = values[index]
        overwrite_digest = (overwrite_digest + old) & MASK64
        values[index] = scramble((old + step + 1) & MASK64)
    rotation_digest = sum(values[step * stride % total] for step in range(rotations)) & MASK64
    return dict(construction=0, drop=0, hit=positive, dependent_hit=positive,
                miss=(reads * ABSENT) & MASK64, mixed=mixed,
                overwrite=overwrite_digest, rotate=rotation_digest)


def comparison(candidate, parameters, grouped, controls=CONTROLS):
    # Each control is selected from its cell median, then held fixed for all
    # seed-paired ratios. Arithmetic remains exact until JSON serialization.
    winner = min(controls, key=lambda b: midpoint(grouped[(b, *parameters)].values()))
    cv = grouped[(candidate, *parameters)]
    rv = grouped[(winner, *parameters)]
    assert set(cv) == set(rv) == set(SEEDS)
    paired = {s: Fraction(cv[s], rv[s]) for s in SEEDS}
    return dict(candidate=candidate, parameters=parameters, control=winner,
                ratio_of_medians=Fraction(midpoint(cv.values()), midpoint(rv.values())),
                median_paired_ratio=midpoint(paired.values()),
                paired_wins=sum(x < 1 for x in paired.values()),
                paired_ties=sum(x == 1 for x in paired.values()),
                paired_ratios=paired)


def flatten_json(value):
    if isinstance(value, Fraction):
        return float(value)
    if isinstance(value, dict):
        return {str(k): flatten_json(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [flatten_json(v) for v in value]
    return value


def main():
    args, repo = arguments()
    folder = repo / STUDY / 'results/diagnostic-01'
    env = json.loads((folder / 'environment.json').read_text())
    assert env['source'] == '974df0170de3a79ea8e5baac74979a7ceb2394f1'
    assert env['physical_core_exclusivity'] == 'not established'
    assert env['read_ops'] == 1048576 and env['rotate_ops'] == 2048
    assert env['tracked_changes'] == ''
    file_hashes = {p.name: sha(p) for p in sorted(folder.iterdir()) if p.is_file()}
    for stem in ('trials', 'processes'):
        assert file_hashes[stem + '.csv'] == env[stem + '_sha256']
    build = env['build_provenance']
    assert build['source'] == env['source']
    assert build['binary_sha256'] == env['binary_sha256']
    binary = args.binary.resolve() if args.binary is not None else Path(env['binary'])
    binary_hash_check = 'not_replayed'
    if binary.is_file():
        assert sha(binary) == env['binary_sha256'], binary
        binary_hash_check = 'matched'
    assert build['features'] == [] and not build['default_features']
    assert build['target'] == 'x86_64-unknown-linux-gnu'
    assert build['rustflags'] == '-C target-cpu=native'
    assert build['rustc'] == env['rustc'] and 'release: 1.100.0\n' in env['rustc']
    assert build['cargo'] == env['cargo']
    for name, expected_hash in build['sources_sha256'].items():
        assert sha(repo / name) == expected_hash, name
    review_hash_file = repo / STUDY / 'review/harness-review-hashes.json'
    reviewed_hashes = json.loads(review_hash_file.read_text())
    for name, expected_hash in reviewed_hashes.items():
        assert sha(repo / STUDY / name) == expected_hash, name

    scheduled = [tuple(config) for config in env['variant_order']]
    independently_expected = set(itertools.product(SEEDS, PAGES, OCCUPANCIES, MODES, BACKENDS))
    assert len(scheduled) == len(set(scheduled)) == len(independently_expected) == 560
    assert set(scheduled) == independently_expected
    assert env['completed_cases'] == 560 and env['raw_rows'] == 4480

    rows = read_csv(folder, 'trials.csv')
    processes = read_csv(folder, 'processes.csv')
    assert len(rows) == 4480 and len(processes) == 560
    process_by_id = {int(x['trial']): x for x in processes}
    assert len(process_by_id) == 560 and set(process_by_id) == set(range(560))
    assert all(int(x['exit_code']) == 0 for x in processes)

    independent_digests = {
        (seed, occ * pages): trace_checksums(seed, occ * pages, env['read_ops'], env['rotate_ops'])
        for seed, pages, occ in itertools.product(SEEDS, PAGES, OCCUPANCIES)
    }
    expected_row_ids = {
        (backend, occ, pages, mode, seed, phase)
        for seed, pages, occ, mode, backend in independently_expected for phase in PHASES
    }
    ids = set()
    grouped = defaultdict(dict)
    by_trial = defaultdict(dict)
    memory_seen = defaultdict(set)
    operations_by_phase = Counter()
    for row in rows:
        trial = int(row['trial'])
        assert 0 <= trial < 560
        seed, pages, occ, mode, backend = scheduled[trial]
        assert (row['backend'], int(row['occupancy']), int(row['pages']), row['mode'], int(row['seed'])) == (backend, occ, pages, mode, seed)
        phase = row['workload']
        assert phase in PHASES
        identity = (backend, occ, pages, mode, seed, phase)
        assert identity not in ids
        ids.add(identity)
        total = occ * pages
        operations = total if phase in ('construction', 'drop') else (
            min(env['read_ops'], 65536) if phase == 'overwrite' else (
                2 * env['rotate_ops'] if phase == 'rotate' else env['read_ops']))
        assert int(row['operations']) == operations
        operations_by_phase[phase] += operations
        assert int(row['elapsed_ns']) > 0 and int(row['errors']) == 0
        rate = Fraction(int(row['elapsed_ns']), operations)
        close(row['ns_per_op'], rate)
        assert int(row['checksum']) == independent_digests[(seed, total)][phase], identity
        assert int(row['resident_bytes']) == pages * EXPECTED_PAGE_BYTES[backend]
        grouped[(backend, occ, pages, mode, phase)][seed] = rate
        by_trial[trial][phase] = row
        memory_seen[backend].add(int(row['resident_bytes']) // pages)
    assert ids == expected_row_ids
    assert all(set(x) == set(SEEDS) for x in grouped.values())
    assert all(set(x) == set(PHASES) for x in by_trial.values())

    phase_stats = {key: stats(values.values()) for key, values in grouped.items()}
    phase_comparisons = [comparison(candidate, (occ, pages, mode, phase), grouped)
                         for candidate, occ, pages, mode, phase in itertools.product(
                             ('polynomial', 'selected_polynomial'), OCCUPANCIES, PAGES, MODES, PHASES)]
    lifecycles = defaultdict(dict)
    lifecycle_by_trial = {}
    process_stats = []
    for trial, config in enumerate(scheduled):
        seed, pages, occ, mode, backend = config
        total = sum(int(row['elapsed_ns']) for row in by_trial[trial].values())
        lifecycle_by_trial[trial] = total
        lifecycles[(backend, occ, pages, mode)][seed] = Fraction(total)
        process = process_by_id[trial]
        wall = Fraction(process['wall_seconds'])
        cpu = Fraction(process['user_seconds']) + Fraction(process['system_seconds'])
        assert wall > 0 and cpu >= 0
        assert Fraction(total, 10 ** 9) <= wall
        process_stats.append(dict(trial=trial, config=config, wall_seconds=wall,
                                  cpu_seconds=cpu, cpu_to_wall=cpu / wall,
                                  timed_to_process_wall=Fraction(total, 10 ** 9) / wall))
    life_stats = {key: stats(values.values()) for key, values in lifecycles.items()}
    life_comparisons = [comparison(candidate, (occ, pages, mode), lifecycles)
                        for candidate, occ, pages, mode in itertools.product(
                            ('polynomial', 'selected_polynomial'), OCCUPANCIES, PAGES, MODES)]
    guarded_life = [comparison('guarded_polynomial', (occ, pages, mode), lifecycles,
                               tuple(c for c in CONTROLS if c != 'guarded_polynomial'))
                    for occ, pages, mode in itertools.product(OCCUPANCIES, PAGES, MODES)]

    # Read derived artifacts only after reconstructing raw truth above.
    saved_summary = read_csv(folder, 'summary.csv')
    assert len(saved_summary) == len(phase_stats) == 896
    seen = set()
    for row in saved_summary:
        key = (row['backend'], int(row['occupancy']), int(row['pages']), row['mode'], row['workload'])
        assert key not in seen
        seen.add(key)
        item = phase_stats[key]
        assert int(row['repetitions']) == 5
        for field, reference in [('median_ns_per_op', 'median'), ('min_ns_per_op', 'minimum'),
                                 ('max_ns_per_op', 'maximum'), ('mad_ns_per_op', 'mad')]:
            close(row[field], item[reference])
        close(row['resident_bytes_median'], EXPECTED_PAGE_BYTES[key[0]] * key[2])
    assert seen == set(phase_stats)

    def check_comparison_file(filename, expected, lifecycle=False):
        data = read_csv(folder, filename)
        expected_index = {(x['candidate'], *x['parameters']): x for x in expected}
        assert len(data) == len(expected_index)
        observed = set()
        for row in data:
            key = (row['candidate'], int(row['occupancy']), int(row['pages']), row['mode'])
            if not lifecycle:
                key += (row['workload'],)
            assert key not in observed
            observed.add(key)
            item = expected_index[key]
            assert row['strongest_consistent_control' if lifecycle else 'strongest_control'] == item['control']
            for field in ('ratio_of_medians', 'median_paired_ratio'):
                close(row[field], item[field])
            assert int(row['paired_wins']) == item['paired_wins']
            assert int(row['paired_trials']) == 5
        assert observed == set(expected_index)

    check_comparison_file('comparisons.csv', phase_comparisons)
    check_comparison_file('lifecycle_comparisons.csv', life_comparisons, True)
    saved_lifecycle = read_csv(folder, 'lifecycle.csv')
    assert len(saved_lifecycle) == 560
    assert len({int(x['trial']) for x in saved_lifecycle}) == 560
    for row in saved_lifecycle:
        trial = int(row['trial'])
        assert int(row['lifecycle_ns']) == lifecycle_by_trial[trial]
        seed, pages, occ, mode, backend = scheduled[trial]
        assert (row['backend'], int(row['occupancy']), int(row['pages']), row['mode'], int(row['seed'])) == (backend, occ, pages, mode, seed)
    saved_life_stats = read_csv(folder, 'lifecycle_summary.csv')
    assert len(saved_life_stats) == len(life_stats) == 112
    seen_life = set()
    for row in saved_life_stats:
        key = (row['backend'], int(row['occupancy']), int(row['pages']), row['mode'])
        assert key not in seen_life
        seen_life.add(key)
        assert int(row['seeds']) == 5
        for field, reference in [('median_lifecycle_ns', 'median'), ('min_lifecycle_ns', 'minimum'),
                                 ('max_lifecycle_ns', 'maximum'), ('mad_lifecycle_ns', 'mad')]:
            close(row[field], life_stats[key][reference])
    assert seen_life == set(life_stats)

    outcomes = {}
    for candidate in ('polynomial', 'selected_polynomial'):
        phase_results = [x for x in phase_comparisons if x['candidate'] == candidate]
        lifecycle_results = [x for x in life_comparisons if x['candidate'] == candidate]
        outcomes[candidate] = dict(
            phase_cells=len(phase_results), strict_median_wins=sum(x['ratio_of_medians'] < 1 for x in phase_results),
            median_ties=sum(x['ratio_of_medians'] == 1 for x in phase_results),
            phase_median_ratio_range=[min(x['ratio_of_medians'] for x in phase_results), max(x['ratio_of_medians'] for x in phase_results)],
            paired_win_counts=Counter(x['paired_wins'] for x in phase_results),
            lifecycle_cells=len(lifecycle_results), lifecycle_median_wins=sum(x['ratio_of_medians'] < 1 for x in lifecycle_results),
            lifecycle_ratio_range=[min(x['ratio_of_medians'] for x in lifecycle_results), max(x['ratio_of_medians'] for x in lifecycle_results)],
            lifecycle_paired_win_counts=Counter(x['paired_wins'] for x in lifecycle_results),
            by_phase={phase:dict(cells=16, median_wins=sum(x['ratio_of_medians'] < 1 for x in phase_results if x['parameters'][-1] == phase),
                                 min_ratio=min(x['ratio_of_medians'] for x in phase_results if x['parameters'][-1] == phase),
                                 max_ratio=max(x['ratio_of_medians'] for x in phase_results if x['parameters'][-1] == phase)) for phase in PHASES})

    spread = []
    for key, st in phase_stats.items():
        values = grouped[key]
        spread.append(dict(cell=key, max_to_min=st['maximum'] / st['minimum'],
                           relative_mad=st['mad'] / st['median'], values_by_seed=values,
                           trial_ids={seed: next(int(r['trial']) for r in rows if
                                      (r['backend'], int(r['occupancy']), int(r['pages']), r['mode'], r['workload'], int(r['seed'])) == (*key, seed)) for seed in SEEDS}))
    largest_spread = {
        name: sorted((x for x in spread if x['cell'][-1] in phases),
                     key=lambda x: x['max_to_min'], reverse=True)[:10]
        for name, phases in [('reads', set(PHASES[1:5])), ('updates', {'overwrite', 'rotate'}), ('allocation_drop', {'construction', 'drop'})]
    }

    # Full-page uniform examples are structural corners, not selected winners.
    representative = []
    for pages, phase in itertools.product(PAGES, ('construction', 'hit', 'miss', 'mixed', 'dependent_hit', 'rotate')):
        entry = dict(occupancy=8, pages=pages, mode='uniform', phase=phase,
                     medians_ns_per_op={backend:phase_stats[(backend, 8, pages, 'uniform', phase)]['median'] for backend in BACKENDS})
        representative.append(entry)

    algebraic_comparisons = []
    for occ, pages, mode, phase in itertools.product(OCCUPANCIES, PAGES, MODES, PHASES[1:5]):
        c1 = phase_stats[('polynomial', occ, pages, mode, phase)]['median']
        c2 = phase_stats[('selected_polynomial', occ, pages, mode, phase)]['median']
        guard = phase_stats[('guarded_polynomial', occ, pages, mode, phase)]['median']
        algebraic_comparisons.append(dict(occupancy=occ,pages=pages,mode=mode,phase=phase,
                                          selected_over_base=c2/c1, selected_over_guard= c2/guard))

    verification = read_csv(folder, 'processes.csv')
    process_wall_sum = sum(Fraction(x['wall_seconds']) for x in verification)
    phase_time_sum = Fraction(sum(lifecycle_by_trial.values()), 10 ** 9)
    endpoint_span = int((datetime.fromisoformat(env['finished_utc'].replace('Z', '+00:00')) -
                         datetime.fromisoformat(env['started_utc'].replace('Z', '+00:00'))).total_seconds())
    assert phase_time_sum <= process_wall_sum <= endpoint_span + 1
    assert all(operations_by_phase[phase] == 560 * 1048576 for phase in PHASES[1:5])
    report = dict(
        evidence_kind='independent recomputation of existing nonexclusive diagnostic data; no new benchmark',
        all_performed_checks_passed=True, numerical_checks_passed=True,
        source=env['source'], binary_sha256=env['binary_sha256'],
        binary_hash_check=binary_hash_check,
        binary_hash_check_path=str(binary),
        binary_hash_check_note=(
            'Available binary bytes match the recorded SHA-256; no rebuild or execution was performed.'
            if binary_hash_check == 'matched' else
            'Historical binary is unavailable. Its bytes were not checked; raw/source/manifest checks do not establish full binary provenance replay.'),
        source_and_manifest_hash_checks='matched',
        harness_review_hashes_sha256=sha(review_hash_file),
        file_hashes=file_hashes, verified_compiled_source_count=len(build['sources_sha256']),
        coverage=dict(processes=560, raw_rows=4480, phase_summary_cells=896,
                      phase_comparisons=256, lifecycle_summary_cells=112, lifecycle_comparisons=32),
        independently_recomputed_digest_rows=4480,
        page_bytes=EXPECTED_PAGE_BYTES,
        requested_bytes_at_4096_pages={k: v*4096 for k,v in EXPECTED_PAGE_BYTES.items()},
        outcomes=outcomes, lifecycle_comparisons=life_comparisons,
        guarded_lifecycle_comparisons=guarded_life,
        all_phase_comparisons=phase_comparisons,
        representative_full_page_uniform=representative,
        within_algebra_read_comparisons=algebraic_comparisons,
        largest_spreads=largest_spread,
        process_cpu_wall=dict(minimum=min(x['cpu_to_wall'] for x in process_stats),
                              median=midpoint(x['cpu_to_wall'] for x in process_stats),
                              maximum=max(x['cpu_to_wall'] for x in process_stats),
                              below_95_percent=sum(x['cpu_to_wall'] < Fraction(95,100) for x in process_stats),
                              lowest_cases=sorted(process_stats,key=lambda x:x['cpu_to_wall'])[:10]),
        operations_by_phase=operations_by_phase,
        process_summed_wall_seconds=process_wall_sum,
        timing_plausibility=dict(
            displayed_utc_endpoint_span_seconds=endpoint_span,
            endpoint_duration_interval_seconds=[endpoint_span-1, endpoint_span+1],
            summed_child_wall_seconds=process_wall_sum,
            summed_timed_phase_seconds=phase_time_sum,
            child_time_outside_timed_phases_seconds=process_wall_sum-phase_time_sum,
            controller_time_interval_seconds=[Fraction(endpoint_span-1)-process_wall_sum,
                                              Fraction(endpoint_span+1)-process_wall_sum],
            all_child_phase_sums_within_child_wall=True),
        decision='reject these C1/C2 prototypes for engine integration on this diagnostic evidence; retain proofs and failures; no universal impossibility claim')
    rendered = json.dumps(flatten_json(report), indent=2, sort_keys=True) + '\n'
    if args.output is None:
        print(rendered, end='')
    else:
        args.output.write_text(rendered)


if __name__ == '__main__':
    main()
