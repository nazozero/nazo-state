"""Summarize the A/AA/B timing factors. Run with 'typed' or 'conditional' and a JSONL file."""
import argparse
import csv
import json
import math
import statistics
import sys
from collections import defaultdict
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('panel', choices=['typed', 'conditional'])
parser.add_argument('file', type=Path)
args = parser.parse_args()
groups = defaultdict(dict)
for line in args.file.read_text().splitlines():
    row = json.loads(line)
    if row.get('kind', row.get('measure')) != 'time':
        continue
    if args.panel == 'typed':
        label = str(row['keys'])
        ns, operations, p99, p999 = (row[k] for k in ('elapsed_ns', 'operations', 'p99_ns', 'p999_ns'))
    else:
        label = row['mode'] + '/' + row['profile']
        ns, operations, p99, p999 = (row[k] for k in ('ns', 'commands', 'batch_p99_ns', 'batch_p999_ns'))
    groups[label][row['round'], row['arm']] = (ns / operations, p99, p999)
out = csv.writer(sys.stdout, lineterminator='\n')
out.writerow(['profile','metric','A','AA','B','median_B_over_geomean_A_AA','median_AA_over_A','B_below_both','rounds'])
for label, cells in groups.items():
    rounds = sorted({r for r, _ in cells})
    assert all((r, a) in cells for r in rounds for a in ('A','AA','B'))
    for i, unit in enumerate(('ns_per_operation','p99_ns','p999_ns')):
        vals = [[cells[r,a][i] for r in rounds] for a in ('A','AA','B')]
        triples = list(zip(*vals))
        def middle(values):
            return round(statistics.median(values), 6)
        out.writerow([label, unit, *(middle(v) for v in vals),
                      middle(b/math.sqrt(a*aa) for a,aa,b in triples),
                      middle(aa/a for a,aa,b in triples),
                      sum(b < min(a,aa) for a,aa,b in triples), len(rounds)])
