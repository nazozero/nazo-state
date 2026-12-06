import itertools,json,statistics
from pathlib import Path
x=[json.loads(line) for line in Path('trace-summary.jsonl').read_text().splitlines()]
assert len(x)==18 and {(r['round'],r['arm']) for r in x}==set(itertools.product(range(6),('main-a','main-b','candidate')))
assert all(r['samples']==100000 for r in x)
print('verified client replies',sum(r['samples'] for r in x))
for arm in ('all','main-a','main-b','candidate'):
    group=[r for r in x if arm=='all' or r['arm']==arm]
    for key in ('worst100_server_step_wall_fraction_median','worst100_server_step_cpu_upper_fraction_median','worst100_presend_fraction_median'):
        values=[r[key]*100 for r in group]
        print(arm,key,f'{statistics.median(values):.2f}% [{min(values):.2f}–{max(values):.2f}%]')
