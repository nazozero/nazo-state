#!/usr/bin/env python3
import argparse,csv,json,subprocess
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('binary',type=Path)
p.add_argument('out',type=Path)
p.add_argument('--cpus',default='1,2,3,4')
p.add_argument('--calls-per-lane',type=int,default=524288)
a=p.parse_args();a.out.mkdir(parents=True,exist_ok=True)
orders=['owned,same,offset','offset,same,owned','same,offset,owned','owned,offset,same']
rows=[]
def execute(rep,mode,engine,order,n):
    args=[str(a.binary.resolve()),engine,a.cpus,str(n),str(707+rep),mode,order]
    tag=f'{rep}-{engine}-{mode}'
    dest=a.out/(tag+'.jsonl')
    if not dest.exists():
        with (a.out/'commands.jsonl').open('a') as f:print(json.dumps(args),file=f)
        got=subprocess.check_output(args,text=True,timeout=180)
        raw=[json.loads(line) for line in got.splitlines()]
        assert len(raw)==3 and sorted(r['layout'] for r in raw)==['offset','owned','same']
        dest.write_text(got)
    for line in dest.read_text().splitlines():
        r=json.loads(line);r['rep']=rep;rows.append(r)
    print(tag,flush=True)
for engine in ['nazo','kevy']:
    execute(0,'exact-oracle',engine,orders[0],16384)
for rep,order in enumerate(orders):
    engines=['nazo','kevy'] if rep%2==0 else ['kevy','nazo']
    modes=['untimed','sampled'] if rep%2==0 else ['sampled','untimed']
    for engine in engines:
        for mode in modes:execute(rep,mode,engine,order,a.calls_per_lane)
fields=list(rows[0])
with (a.out.parent/'results.csv').open('w',newline='') as f:
    w=csv.DictWriter(f,fields);w.writeheader();w.writerows(rows)
