#!/usr/bin/env python3
"""Pair the entire predeclared panel, without dropping inconvenient windows."""
import argparse
import csv
import hashlib
import json
import pathlib
import statistics as st

P = pathlib.Path
METRICS = {
    'qps': (lambda r: r['qps'], -1),
    'cpu_ns_per_op': (lambda r: r['cpu_ns_per_op'], 1),
    'p99_ns': (lambda r: r['p99_ns'], 1),
    'p999_ns': (lambda r: r['p999_ns'], 1),
    'pss_kib': (lambda r: r['memory_kib']['Pss'], 1),
    'pss_anon_kib': (lambda r: r['memory_kib']['Pss_Anon'], 1),
    'pss_file_kib': (lambda r: r['memory_kib']['Pss_File'], 1),
    'rss_kib': (lambda r: r['memory_kib']['Rss'], 1),
}

def sha(path):
    return hashlib.sha256(P(path).read_bytes()).hexdigest()

def pairs(rows, phase, cell, arm, base, metric):
    value = METRICS[metric][0]
    a = [value(rows[phase, n, cell, arm]) for n in range(6)]
    b = [value(rows[phase, n, cell, base]) for n in range(6)]
    ratios = [x/y for x, y in zip(a, b)]
    return {'arm_values': a, 'base_values': b, 'ratios': ratios,
            'arm_median': st.median(a), 'base_median': st.median(b),
            'paired_ratio_median': st.median(ratios),
            'paired_delta_median': st.median(x-y for x, y in zip(a, b))}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=P)
    args = parser.parse_args()
    root = args.directory
    plan = json.loads((root/'plan.json').read_text())
    raw = [json.loads(s) for s in (root/'windows.jsonl').read_text().splitlines()]
    assert len(raw) == len(plan['windows'])
    assert len(raw) in (144, 276, 420)
    assert plan['rounds'] == 6
    rows = {}
    for i, (r, expected) in enumerate(zip(raw, plan['windows'])):
        assert r['index'] == i and r['complete'], (i, r)
        assert all(r[k] == v for k, v in expected.items()), i
        assert r['qps'] > 0 and r['cpu_ns_per_op'] > 0
        key = tuple(r[k] for k in ('phase', 'round', 'cell_id', 'arm'))
        assert key not in rows, key
        rows[key] = r
    cells = {r['cell_id']: r['cell'] for r in raw}
    results = []
    for cell_id, cell in sorted(cells.items()):
        comparisons = [('aa', 'self', 'parent'), ('ab', 'candidate', 'parent')]
        if cell['surface'] != 'commands' and 'history' not in cell and not cell.get('tracked_reads'):
            comparisons.extend([('ab', 'parent', 'main'), ('ab', 'candidate', 'main')])
        if cell['surface']=='tcp' and 'thread_only' in plan['builds']:
            comparisons.extend([('ab', 'thread_only', 'parent'), ('ab', 'candidate', 'thread_only')])
        for phase, arm, base in comparisons:
            metrics = {}
            for name, (_, direction) in METRICS.items():
                values = pairs(rows, phase, cell_id, arm, base, name)
                aa = pairs(rows, 'aa', cell_id, 'self', 'parent', name)
                offset = abs(aa['paired_ratio_median'] - 1)
                threshold = max(0.05, offset)
                adverse = sum(direction * (v-1) > 0 for v in values['ratios'])
                values.update(aa_offset=offset, adverse_signs=adverse,
                              adverse_flag=(phase == 'ab' and adverse >= 5 and
                                            direction * (values['paired_ratio_median']-1) > threshold))
                metrics[name] = values
            results.append({'cell_id': cell_id, 'cell': cell, 'phase': phase,
                            'arm': arm, 'base': base, 'metrics': metrics})
    summary = {'plan_sha256': sha(root/'plan.json'), 'windows_sha256': sha(root/'windows.jsonl'),
               'reporter_sha256': sha(__file__), 'complete_windows': len(raw),
               'steal_ticks': sum(r['steal_ticks'] for r in raw), 'comparisons': results,
               'limitations': ['Six fixed-work balanced rounds; medians/signs, not a confidence claim.',
                               'TCP P99 is a full pipeline. Embedded P99 samples one complete public API call per 16, with rotating positions, and includes timer overhead.',
                               'Native/Commands PSS includes the identical harness and its preallocated latency buffer.',
                               'Actual main default has fewer capabilities; parent and candidate retain the full default.',
                               'Only Memory performance is measured here. Write/Sync correctness is separate.',
                               'AA exposes host variation; it is never subtracted from measured differences.']}
    (root/'summary.json').write_text(json.dumps(summary, indent=2, sort_keys=True)+'\n')
    with (root/'paired.csv').open('w', newline='') as out:
        writer = csv.writer(out)
        writer.writerow(['cell', 'surface', 'op', 'callers', 'pipeline', 'bytes', 'phase', 'arm', 'base',
                         'metric', 'arm_median', 'base_median', 'paired_percent', 'paired_absolute',
                         'aa_offset_percent', 'adverse_signs', 'adverse_flag', 'six_ratios'])
        for r in results:
            c = r['cell']
            for metric, m in r['metrics'].items():
                writer.writerow([r['cell_id'], c['surface'], c['op'], c['n'], c.get('p', ''), c['size'],
                                 r['phase'], r['arm'], r['base'], metric, m['arm_median'], m['base_median'],
                                 100*(m['paired_ratio_median']-1), m['paired_delta_median'],
                                 100*m['aa_offset'], m['adverse_signs'], m['adverse_flag'], json.dumps(m['ratios'])])
    lines = ['# A actual default release integration panel', '',
             f"All {len(raw)} frozen windows completed. Raw SHA256 `{summary['windows_sha256']}`.", '',
             'Percentages are per-round paired medians. Positive QPS is better; positive CPU/P99/PSS is higher cost.', '',
             '| Surface / operation | Comparison | QPS | CPU/op | P99 | P99.9 | PSS KiB Δ | PSS anon KiB Δ |',
             '|---|---|---:|---:|---:|---:|---:|---:|']
    for r in results:
        c, m = r['cell'], r['metrics']
        label = f"{c['surface']} {c['op']} {c['n']} callers / {c['size']} B"
        if 'p' in c: label += f" / P{c['p']}"
        if 'history' in c: label += f" / {c['history']}"
        if c.get('tracked_reads'): label += ' / every caller tracking ON'
        pct = lambda name: f"{100*(m[name]['paired_ratio_median']-1):+.2f}%" + (' !' if m[name]['adverse_flag'] else '')
        lines.append(f"| {label} | {r['phase']} {r['arm']}/{r['base']} | {pct('qps')} | {pct('cpu_ns_per_op')} | {pct('p99_ns')} | {pct('p999_ns')} | {m['pss_kib']['paired_delta_median']:+.0f} | {m['pss_anon_kib']['paired_delta_median']:+.0f} |")
    lines.extend(['', 'An exclamation mark follows the predeclared adverse rule (> max(5%, absolute AA median offset), with at least five adverse signs). It is a review flag, not statistical proof.', '', '## Scope and limitations', ''])
    lines.extend('- '+s for s in summary['limitations'])
    (root/'SUMMARY.md').write_text('\n'.join(lines)+'\n')
    print(json.dumps({'windows': len(raw), 'comparisons': len(results), 'steal_ticks': summary['steal_ticks'],
                      'adverse_metrics': sum(m['adverse_flag'] for r in results for m in r['metrics'].values())}))

if __name__ == '__main__':
    main()
