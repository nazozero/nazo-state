"""Check the full-report and single allocation query independently, including A/A."""
import csv
import json
from pathlib import Path
from statistics import median
import sys


def summarize(root):
    out = csv.writer(sys.stdout)
    out.writerow(['group','shards','query','arm','empty_allocated','filled_allocated',
                  'ns_per_call', 'aa_absdev_pct', 'paired_pct', *[f'r{i}_pct' for i in range(1, 7)]])
    for tag in ('roll-iqu','roll-pu5'):
        f = root / 'original' / tag / 'levels.jsonl'
        data = {}
        sizes = {}
        for line in f.read_text().splitlines():
            row = json.loads(line)
            n, full, a = row['shards'], row['full'], row['arm']
            count = min(8388608 // n, 1048576) if full else 1048576
            key = (n, full, a, row['r'])
            assert key not in data and row['payload'] == 7300
            assert count == row['iters'] and row['ns'] > 0
            assert 0 < row['empty'] <= row['allocated']
            data[key] = row['ns'] / count
            sizes.setdefault((n,a), []).append((row['empty'],row['allocated']))
        assert len(data) == 180
        for n in (1,64,256,1024,65536):
            assert len(set(v[0] for a in ('anchor','self') for v in sizes[n,a])) == 1
            for full in (False, True):
                def series(a):
                    return [data[n,full,a,r] for r in range(6)]
                def change(a):
                    return [100*(u/v-1) for u,v in zip(series(a),series('anchor'))]
                aa = median(map(abs, change('self')))
                for arm in ('anchor','self','local'):
                    s = sizes[n,arm]
                    assert len(s) == 12 and len({v[0] for v in s}) == 1
                    diff = change(arm)
                    out.writerow([tag,n, 'full' if full else 'allocated',arm,
                                  s[0][0],median(v[1] for v in s),
                                  *[round(t,5) for t in [median(series(arm)),aa,median(diff),*diff]]])


if __name__ == '__main__':
    summarize(Path(sys.argv[1]))
