import json, math, sys
from collections import defaultdict
from pathlib import Path
from statistics import median

def stats(x):
    return f'{median(x):.3f} [{min(x):.3f},{max(x):.3f}] {sum(v < 1 for v in x)}/{len(x)}'

def summarize(name, group, metrics):
    path=Path(name+'.jsonl')
    if not path.exists(): return
    cells=defaultdict(dict)
    rows=[json.loads(line) for line in path.read_text().splitlines()]
    for row in rows:
        key=tuple(row[g] for g in group)
        assert (row['round'],row['arm']) not in cells[key]
        cells[key][row['round'],row['arm']]=row
    print(name,len(rows))
    for groupkey, cell in sorted(cells.items()):
        rounds=sorted({r for r,arm in cell})
        arms=sorted({arm for _,arm in cell if arm != 'main-a'})
        for metric in metrics:
            items=[]
            for arm in arms:
                vals=[]
                for i in rounds:
                    if any((i,a) not in cell for a in {arm,'main-a','main-b'}): continue
                    a,b,v=(cell[i,n][metric] for n in ('main-a','main-b',arm))
                    base=a if arm=='main-b' else math.sqrt(a*b)
                    if base>0: vals.append(v/base)
                items.append(f'{arm}={stats(vals) if vals else "-"}')
            print(groupkey,metric,'; '.join(items))
summarize('reopen',['width','mode'],['ready_ns'])
summarize('wire',['op'],['wall_ns','server_cpu_ns','p99_ns','p999_ns'])
summarize('sync',['width'],['wall_ns','p99_ns'])
if Path('shrink.jsonl').exists():
    rows=[json.loads(line) for line in Path('shrink.jsonl').read_text().splitlines()]
    for arm in ('hold','trim'):
        sub=[r for r in rows if r['arm']==arm]
        if not sub: continue
        print('shrink',arm,len(sub),{k:median(r[k] for r in sub) for k in ('pre_pss_kib','post_pss_kib','maintenance_ns','refill_ns','refill_pss_kib')})
summarize('mixed',['period'],['schedule_p999_ns','send_p999_ns','presend_p999_ns'])
