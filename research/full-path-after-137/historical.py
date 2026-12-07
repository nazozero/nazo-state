"""Check an external paired-rounds.csv without assuming its missing commit metadata."""
import argparse
import collections
import csv
import hashlib
import math
import statistics
from pathlib import Path

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('paired', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    checksum = hashlib.sha256(args.paired.read_bytes()).hexdigest()
    assert checksum == '4362141c438752235d2ca3dc32d3e78b20809ecd1e1051b3c22a473063354001'
    with args.paired.open(encoding='utf-8-sig') as f:
        rows = list(csv.DictReader(f))
    groups = collections.defaultdict(lambda: collections.defaultdict(list))
    seen = set()
    checked = 0
    for row in rows:
        ident = tuple(row[c] for c in ('host','layer','panel','profile','contract','cmd','round'))
        assert ident not in seen
        seen.add(ident)
        assert row['A_status'] == row['B_status'] == 'OK'
        for field, value in row.items():
            if field.startswith('B_over_A_') and value:
                name = field[len('B_over_A_'):]
                a,b = float(row['A_'+name]),float(row['B_'+name])
                assert math.isclose(float(value), b/a, rel_tol=1e-10)
                groups[ident[:-1]][name].append(float(value))
                checked += 1
    with args.out.open('w') as f:
        w = csv.writer(f, lineterminator='\n')
        w.writerow(['host','layer','panel','profile','contract','cmd','metric','pairs','median_B_over_A','B_below_A'])
        for key,metrics in sorted(groups.items()):
            for name,x in sorted(metrics.items()):
                w.writerow([*key,name,len(x),statistics.median(x),sum(r<1 for r in x)])
    print(f'{len(rows)} pairs, {len(groups)} host/scenario groups, {checked} supplied ratios verified')
if __name__ == '__main__':
    main()
