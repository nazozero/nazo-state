"""Recompute paired ratios, absolute medians, and signs from the raw CSVs."""
import csv
from pathlib import Path
import statistics
import sys

writer = csv.writer(sys.stdout, lineterminator='\n')
writer.writerow(('panel','mode','operation','value_bytes','variant','metric','baseline_median','variant_median','median_paired_ratio','lower_pairs','pairs'))
for panel in ('pairs', 'extended', 'control'):
    with Path(__file__).with_name(panel + '.csv').open() as f:
        rows = list(csv.DictReader(f))
    for mode, op, size in sorted({(r['mode'], r['op'], r['size']) for r in rows}):
        subset = {(r['round'], r['variant']): r for r in rows if (r['mode'], r['op'], r['size']) == (mode, op, size)}
        rounds = sorted({r for r,_ in subset}, key=int)
        for tag in sorted({t for _,t in subset} - {'baseline'}):
            for key in ('throughput', 'cpu_ns_per_op', 'p99_batch_us', 'pss_kib'):
                a=[float(subset[r,'baseline'][key]) for r in rounds]
                b=[float(subset[r,tag][key]) for r in rounds]
                ratios = [v/x for x,v in zip(a,b)]
                writer.writerow((panel,mode,op,size,tag,key,round(statistics.median(a),3),round(statistics.median(b),3),round(statistics.median(ratios),4),sum(x < 1 for x in ratios),len(ratios)))
