"""Read the actual per-process stdout before recomputing all Sync paired results."""
import hashlib
import json
import math
from pathlib import Path
import statistics
import sys
def read(p):return json.loads(p.read_bytes())
root=Path(sys.argv[1])
plan=read(root/'plan.json');summary=read(root/'summary.json')
rows=[json.loads(l) for l in (root/'rows.jsonl').read_bytes().splitlines()]
assert len(rows)==24
for i,r in enumerate(rows):
    w,rep,arm=r['cell'],r['round'],r['arm']
    assert w==('replace' if i<12 else 'remove') and rep==i%12//2+1 and plan['order'][str(rep)][i%2]==arm
    data=(root/f'{w}-{rep}-{arm}.txt').read_bytes()
    assert hashlib.sha256(data).hexdigest()==r['stdout_sha256']
    lines=data.decode('ascii').splitlines(); field=lines.pop().split()
    assert field[0]=='RESULT' and list(map(int,field[1:]))==[r[k] for k in ('wall','cpu','alloc','realloc','rss_kib','pss_kib')]
    times=sorted(map(int,lines));n=len(times)
    assert n==r['n']==2048 and r['live_and_reopen_keys']==4096 and r['wal_frames']==2049
    assert r['p999'] is None
    for key,q in [('p95',.95),('p99',.99)]:
        assert times[math.ceil(n*q)-1]==r[key]
for w in ('replace','remove'):
    group=[r for r in rows if r['cell']==w]
    assert len({r['wal_sha256'] for r in group})==1
    for k in ('wall','cpu','alloc','realloc','rss_kib','pss_kib','p95','p99'):
        ratios=[]
        for i in range(1,7):
            vals={r['arm']:r[k] for r in group if r['round']==i}
            x,y=vals['static'],vals['dynamic']
            ratios.append((x/y if k=='wall' else y/x) if x and y else None)
        rec=summary[w+'/'+('ops_per_sec' if k=='wall' else k)]
        assert ratios==rec['pairs'] and rec['median']==(statistics.median(ratios) if None not in ratios else None)
print('24 processes, 49,152 synchronous batches, all ordered latencies and six within-pair ratios verified')
