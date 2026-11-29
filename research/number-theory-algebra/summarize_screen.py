#!/usr/bin/env python3
"""Recompute all cells and seed-matched candidate/control ratios from raw rows."""
import csv
import hashlib
import json
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys


def main():
    folder = Path(sys.argv[1])
    manifest = json.loads((folder / 'environment.json').read_text())
    for name in ['trials', 'processes']:
        assert hashlib.sha256((folder / f'{name}.csv').read_bytes()).hexdigest() == manifest[f'{name}_sha256']
    configs = manifest['variant_order']
    workloads = ['construction', 'hit', 'miss', 'mixed', 'dependent_hit', 'overwrite', 'rotate', 'drop']
    assert manifest['completed_cases'] == len(configs)
    assert manifest['raw_rows'] == 8 * len(configs)
    rows = list(csv.DictReader((folder / 'trials.csv').open()))
    assert len(rows) == 8 * len(configs)
    processes = list(csv.DictReader((folder / 'processes.csv').open()))
    assert len(processes) == len(configs)
    assert {int(p['trial']) for p in processes} == set(range(len(configs)))
    assert all(int(p['exit_code']) == 0 for p in processes)
    expected = set()
    expected_seeds = defaultdict(set)
    for trial, (seed, pages, occupancy, mode, backend) in enumerate(configs):
        for workload in workloads:
            identity = (backend, str(occupancy), str(pages), mode, str(seed), workload)
            assert identity not in expected, 'Duplicate scheduled configuration.'
            expected.add(identity)
            expected_seeds[(backend, str(occupancy), str(pages), mode, workload)].add(seed)
    groups = defaultdict(list)
    identities = set()
    checksums = defaultdict(set)
    for row in rows:
        identity = tuple(row[k] for k in ['backend', 'occupancy', 'pages', 'mode', 'seed', 'workload'])
        assert identity not in identities
        identities.add(identity)
        seed, pages, occupancy, mode, backend = configs[int(row['trial'])]
        assert identity[:5] == (backend, str(occupancy), str(pages), mode, str(seed))
        operations = {
            'construction': pages * occupancy, 'drop': pages * occupancy,
            'hit': manifest['read_ops'], 'miss': manifest['read_ops'],
            'mixed': manifest['read_ops'], 'dependent_hit': manifest['read_ops'],
            'overwrite': min(manifest['read_ops'], 65_536), 'rotate': 2 * manifest['rotate_ops']}
        assert int(row['operations']) == operations[row['workload']]
        assert int(row['errors']) == 0
        value = int(row['elapsed_ns']) / int(row['operations'])
        assert abs(value - float(row['ns_per_op'])) <= max(1e-9, abs(value)*1e-12)
        groups[tuple(row[k] for k in ['backend', 'occupancy', 'pages', 'mode', 'workload'])].append((int(row['seed']), value, row))
        checksums[identity[1:]].add(row['checksum'])
    assert identities == expected, 'Missing or unexpected matrix cells.'
    assert all(len(v) == 1 for v in checksums.values()), 'Backends disagree on operation digests.'
    summary = []
    for key, values in sorted(groups.items()):
        assert {v[0] for v in values} == expected_seeds[key]
        assert len(values) == len(expected_seeds[key])
        measured = [x[1] for x in values]
        center = median(measured)
        summary.append(dict(zip(['backend', 'occupancy', 'pages', 'mode', 'workload'], key)) |
                       dict(repetitions=len(values), median_ns_per_op=center,
                            min_ns_per_op=min(measured), max_ns_per_op=max(measured),
                            mad_ns_per_op=median([abs(x-center) for x in measured]),
                            resident_bytes_median=median([int(x[2]['resident_bytes']) for x in values])))
    with (folder / 'summary.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(summary[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(summary)
    index = {(s['backend'], s['occupancy'], s['pages'], s['mode'], s['workload']): s for s in summary}
    decisions = []
    controls = ['scalar', 'swar', 'residue_swar', 'hashbrown', 'guarded_polynomial']
    for key, cell in sorted(index.items()):
        backend, occupancy, pages, mode, workload = key
        if backend not in ['polynomial', 'selected_polynomial']:
            continue
        best = min(controls, key=lambda b: index[(b, occupancy, pages, mode, workload)]['median_ns_per_op'])
        reference = index[(best, occupancy, pages, mode, workload)]
        control_by_seed = {seed: v for seed, v, _ in groups[(best, occupancy, pages, mode, workload)]}
        ratios = [v/control_by_seed[seed] for seed, v, _ in groups[key]]
        decisions.append(dict(candidate=backend, occupancy=occupancy, pages=pages, mode=mode, workload=workload,
                              strongest_control=best,
                              ratio_of_medians=cell['median_ns_per_op']/reference['median_ns_per_op'],
                              median_paired_ratio=median(ratios),
                              paired_wins=sum(x < 1 for x in ratios), paired_trials=len(ratios)))
    with (folder / 'comparisons.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(decisions[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(decisions)
    # A whole fixed-mix lifecycle compares one backend throughout, never a
    # synthetic sum of different per-workload winners. Untimed oracle/trace
    # generation is excluded; this is not an application workload forecast.
    lifecycle_rows = []
    lifecycle_groups = defaultdict(list)
    by_trial = defaultdict(list)
    for row in rows:
        by_trial[int(row['trial'])].append(row)
    for trial, (seed, pages, occupancy, mode, backend) in enumerate(configs):
        phases = by_trial[trial]
        assert len(phases) == 8
        total = sum(int(row['elapsed_ns']) for row in phases)
        lifecycle_rows.append(dict(trial=trial, backend=backend, occupancy=occupancy,
                                   pages=pages, mode=mode, seed=seed, lifecycle_ns=total))
        lifecycle_groups[(backend, occupancy, pages, mode)].append((seed, total))
    with (folder / 'lifecycle.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(lifecycle_rows[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(lifecycle_rows)
    lifecycle_summary = []
    for (backend, occupancy, pages, mode), values in sorted(lifecycle_groups.items()):
        times = [v for _, v in values]
        center = median(times)
        lifecycle_summary.append(dict(backend=backend, occupancy=occupancy, pages=pages, mode=mode,
                                      seeds=len(values), median_lifecycle_ns=center,
                                      min_lifecycle_ns=min(times), max_lifecycle_ns=max(times),
                                      mad_lifecycle_ns=median([abs(v-center) for v in times])))
    with (folder / 'lifecycle_summary.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(lifecycle_summary[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(lifecycle_summary)
    lifecycle_decisions = []
    for (backend, occupancy, pages, mode), values in sorted(lifecycle_groups.items()):
        if backend not in ['polynomial', 'selected_polynomial']:
            continue
        best = min(controls, key=lambda b: median(v for _, v in lifecycle_groups[(b, occupancy, pages, mode)]))
        reference = dict(lifecycle_groups[(best, occupancy, pages, mode)])
        ratios = [v/reference[seed] for seed, v in values]
        lifecycle_decisions.append(dict(candidate=backend, occupancy=occupancy, pages=pages, mode=mode,
                                        strongest_consistent_control=best,
                                        ratio_of_medians=median(v for _, v in values)/median(reference.values()),
                                        median_paired_ratio=median(ratios), paired_wins=sum(v < 1 for v in ratios),
                                        paired_trials=len(ratios)))
    with (folder / 'lifecycle_comparisons.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(lifecycle_decisions[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(lifecycle_decisions)
    (folder / 'verification.json').write_text(json.dumps(dict(
        raw_rows=len(rows), summary_cells=len(summary), matched_comparisons=len(decisions),
        errors=0, duplicate_rows=0,
        aggregate_mean_arithmetic='checked from integer elapsed_ns/operations',
        scheduled_matrix='complete and exact', cross_backend_digests='identical',
        lifecycle='sum of eight timed phases, same backend throughout, artificial fixed mix',
        evidence_kind='diagnostic only; no physical isolation certificate'), indent=2) + '\n')
    print(json.dumps(dict(rows=len(rows), cells=len(summary), comparisons=len(decisions))))


if __name__ == '__main__':
    main()
