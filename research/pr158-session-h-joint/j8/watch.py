"""Validate the complete schedule and derive rates. Run with the results directory as argument."""
import csv, json, runpy, statistics, sys
from pathlib import Path

here = Path(__file__).resolve().parent
dest = Path(sys.argv[1])
arms = 'hbase same8 delta8 spill8 home8 pock8'.split()
plan = list(runpy.run_path(str(here/'s8.py'))['observe'](arms))
rows = [json.loads(line) for line in (dest/'watch.jsonl').read_text().splitlines()]
assert len(plan) == len(rows) == 396
cells = {}
for (arm, r, case), raw in zip(plan, rows):
    writers, readers, pause, ops = case
    assert (arm, r, *case) == tuple(raw[k] for k in ('arm','r','writers','readers','pause_us','ops'))
    assert raw['ns'] > 0 and raw['bad_keys'] == raw['bad_bytes'] == 0
    assert raw['samples'] >= readers and (writers or raw['samples'] == ops)
    if writers and not readers:
        assert raw['samples'] == 0
    group = cells.setdefault(case, {}).setdefault(arm, [])
    assert len(group) == r
    group.append((writers*ops*1e9/raw['ns'] if writers else raw['ns']/ops,
                  raw['samples'],raw['allocated']))
med = statistics.median
with (dest/'watch-pairs.csv').open('w', newline='') as f:
    out=csv.writer(f, lineterminator='\n')
    out.writerow(['writers','readers','pause_us','ops','arm','metric','hbase','absolute',
                  *['pct'+str(i+1) for i in range(6)],'paired_pct','faster','samples','allocated'])
    for case, group in sorted(cells.items()):
        for arm in arms:
            actual,samples,allocated = zip(*group[arm])
            ref = [x[0] for x in group['hbase']]
            assert len(actual) == len(ref) == 6
            pct = [100*(a/b-1) for a,b in zip(actual,ref)]
            wins = sum(x>0 if case[0] else x<0 for x in pct)
            out.writerow([*case,arm,'sets_with_take_per_second' if case[0] else 'usage_ns',
                          *[round(v,4) for v in (med(ref),med(actual),*pct,med(pct))],wins,
                          med(samples),med(allocated)])
print('ok', len(rows), 'windows',sum(x['samples'] for x in rows),'observations')
