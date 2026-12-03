#!/usr/bin/env python3
"""Print per-process medians and within-seed ratios by workload, excluding failures."""
import argparse
import json
from collections import defaultdict
from pathlib import Path
from statistics import median

p = argparse.ArgumentParser()
p.add_argument('raw', type=Path)
p.add_argument('--candidate', default='image')
args = p.parse_args()
groups = defaultdict(dict)
for line in args.raw.read_text().splitlines():
    r = json.loads(line)
    assert r['returncode'] == 0
    m = r['metrics']
    assert m['verified_live'] == m['verified_reopen'] == m['keys']
    tag, arm, pair = r['workload'], r['arm'], r['pair']
    timed = bool(m['timed'])
    row = groups[tag, arm].setdefault(pair, {})
    ops = m['operations']
    if timed:
        assert m['all_n'] == ops
        row.update({k: v / 1000 for k, v in m.items() if k.startswith(('all_', 'overlap_')) and k.endswith('_ns')})
        row['overlap_n'] = m['overlap_n']
    else:
        row.update(ops_s=1e9 * ops / m['wall_ns'], life_ops_s=1e9 * ops / m['life_ns'],
                   cpu_ns_op=m['cpu_ns'] / ops, hwm_mib=max(m['hot_hwm_kib'], m['life_hwm_kib']) / 1024,
                   pss_mib=m['hot_final_pss_kib'] / 1024, kernel_write_mib=m['kernel_write_bytes'] / 2**20,
                   write_mib=m['write_call_bytes'] / 2**20, retained_mib=m['final_file_bytes'] / 2**20,
                   initial_mib=m['initial_file_bytes'] / 2**20, reopen_ms=m['reopen_ns'] / 1e6,
                   median_save_ms=median(m[f'save_{i}_ns'] for i in range(m['rounds'])) / 1e6)
# Existing *_ns latency keys in the TSV are converted to microseconds for this summary.
def unit_name(k):
    return k[:-3] + '_us' if k.endswith('_ns') else k

print('workload\tarm\tquantity\tn\tmedian\tminimum\tmaximum')
for (tag, arm), pairs in groups.items():
    for k in sorted(set().union(*(r.keys() for r in pairs.values()))):
        seq = [r[k] for r in pairs.values() if k in r]
        print(f'{tag}\t{arm}\t{unit_name(k)}\t{len(seq)}\t{median(seq):.4f}\t{min(seq):.4f}\t{max(seq):.4f}')
print('\nworkload\treference\tcandidate\tquantity\tn\tmedian_ratio\tcandidate_lower\tcandidate_higher')
for (tag, ref), base in groups.items():
    if ref == args.candidate:
        continue
    treatment = groups[tag, args.candidate]
    assert set(treatment) == set(base)
    for k in sorted(set().union(*(r.keys() for r in base.values()))):
        ratios = [treatment[i][k]/r[k] for i, r in base.items() if k in r and k in treatment[i] and r[k]]
        if ratios:
            print(f'{tag}\t{ref}\t{args.candidate}\t{unit_name(k)}\t{len(ratios)}\t{median(ratios):.4f}'
                  f'\t{sum(v < 1 for v in ratios)}\t{sum(v > 1 for v in ratios)}')
