#!/usr/bin/env python3
"""Offline recheck of #64's published projections; does not run benchmarks."""
from pathlib import Path
import csv
import hashlib
import json
import math
import statistics
from collections import Counter

ROOT = Path(__file__).resolve().parent


def read_csv(name):
    with (ROOT / 'results' / name).open(newline='') as f:
        return list(csv.DictReader(f))


def main():
    expected = {
        'CNB64-methods.tar.gz': 'f4ebd03c66fdab1aecf719325b825f587c71d8a74096358b1ad4a819bbcbe6ea',
        'CNB64-results.tar.xz': 'bdf32d1e4d9e7078f9ac3f0e7d36af37beacc761101a16dcc8b8c5bce2e3b913',
    }
    for name, digest in expected.items():
        assert hashlib.sha256((ROOT / name).read_bytes()).hexdigest() == digest
    all_rows = read_csv('formal.csv')
    assert len(all_rows) == len({r['id'] for r in all_rows}) == 1270
    selected = [r for r in all_rows if r['work'] == 'read' and r['workers'] == '4'
                and r['keys'] == '65536' and r['payload'] == '64'
                and r['durability'] == 'memory' and r['suite'] in ('core', 'tuning')
                and r['engine'] in ('nazo', 'kevy')]
    assert len(selected) == 60
    flagged = {r['id'] for r in json.loads((ROOT / 'results/transfer_overlap.json').read_text())['groups']['formal']}
    assert not flagged.intersection(r['id'] for r in selected)
    for r in selected:
        assert math.isclose(float(r['ops_s']), int(r['operations']) * 1e9 / int(r['wall_ns']), rel_tol=2e-8)
        assert math.isclose(float(r['cpu_ns_op']), int(r['client_cpu_ns']) / int(r['operations']), rel_tol=2e-8)
        assert r['pass_name'] != 'sampled' or int(r['n']) >= 100_000
    cells = []
    for shards in (64, 256, 1024):
        for mode in ('throughput', 'sampled'):
            rows = [r for r in selected if int(r['shards']) == shards and r['pass_name'] == mode]
            by_pair = {(r['engine'], r['rep']): r for r in rows}
            assert len(by_pair) == len(rows) == 10
            for metric in ('ops_s', 'cpu_ns_op', 'rss_kib', 'pss_kib', 'p95_ns', 'p99_ns', 'p999_ns'):
                vals = []
                for rep in map(str, range(5)):
                    a, b = by_pair['nazo', rep][metric], by_pair['kevy', rep][metric]
                    if a and b:
                        vals.append((rep, float(a), float(b)))
                if not vals:
                    continue
                ratios = [a/b for _, a, b in vals]
                cells.append({'shards': shards, 'pass': mode, 'metric': metric,
                              'pairs': len(vals), 'nazo_median': statistics.median(a for _, a, _ in vals),
                              'kevy_median': statistics.median(b for _, _, b in vals),
                              'ratio_median': statistics.median(ratios), 'ratio_min': min(ratios),
                              'ratio_max': max(ratios), 'nazo_favorable': sum(r > 1 if metric == 'ops_s' else r < 1 for r in ratios),
                              'per_rep_ratios': {rep: a/b for rep, a, b in vals}})
    ablation = read_csv('read_ablation.csv')
    prep = []
    for rep in sorted({r['rep'] for r in ablation}):
        rows = [r for r in ablation if r['rep'] == rep]
        assert len(rows) == 8
        builds = {int(r['construction_ns']) for r in rows}
        assert len(builds) == 1
        build = builds.pop()
        result = {'rep': rep, 'construction_wall_ns': build, 'construction_wall_ns_key': build/65536,
                  'prepared_total_reads': 8388608, 'construction_wall_amortized_ns_read': build/8388608}
        for mode in ('ordinary', 'prepared', 'kevy', 'hashonly'):
            sub = [r for r in rows if r['mode'] == mode]
            assert len(sub) == 2
            for metric in ('cpu_ns', 'wall_ns'):
                result[f'{mode}_{metric}_op'] = sum(int(r[metric]) for r in sub)/sum(int(r['ops']) for r in sub)
        result['lifetime_prepared_wall_ns_op'] = result['prepared_wall_ns_op'] + build/8388608
        result['lifetime_wall_ratio'] = result['lifetime_prepared_wall_ns_op']/result['ordinary_wall_ns_op']
        result['prepared_cpu_ratio_excluding_construction'] = result['prepared_cpu_ns_op']/result['ordinary_cpu_ns_op']
        prep.append(result)
    summary = {'candidate': 'af3f425c13d345e168eddb91dec60ee53baee237',
               'archives': expected, 'formal_rows_by_suite': dict(Counter(r['suite'] for r in all_rows)),
               'observer_phases': len(read_csv('observer.csv')), 'focused_rows': len(selected),
               'flagged_focused_rows': 0, 'cells': cells,
               'prepared': {'independent_rep_units': 5, 'timed_blocks_per_mode_per_pid': 2,
                            'key_count': 65536, 'handle_bytes': 24, 'handle_payload_total_bytes': 1572864,
                            'construction_cpu': None, 'actual_application_key_to_handle_cost': None,
                            'rows': prep},
               'boundary': 'Published result projections rechecked. Original HDR, full raw receipts, sampled profiles and executed ELFs are not present in these archives.'}
    (ROOT / 'read-recheck.json').write_text(json.dumps(summary, ensure_ascii=False, indent=2)+'\n')
    print('Archive SHA-256 checks passed; 60 focused rows numerically checked; wrote read-recheck.json.')


if __name__ == '__main__':
    main()
