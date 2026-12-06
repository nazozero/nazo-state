import json, subprocess
from pathlib import Path
d=Path(__file__).resolve().parent
m='before_pss after_pss refilled_pss shrink_ns refill_ns large_calls large_alloc_bytes'.split()
with (d/'results.jsonl').open('x',buffering=1) as log:
    for kind,reps in [('timing',6),('count',3)]:
        for r in range(reps):
            for target in [1024,2048,65536,1048576]:
                for arm in (('hold','trim') if r%2==0 else ('trim','hold')):
                    out=subprocess.check_output(['taskset','-c','2',str(d/'probe'),arm,str(target),kind],timeout=60)
                    row=dict(zip(m,map(int,out.split()),strict=True))
                    print(json.dumps(dict(kind=kind,round=r,target=target,arm=arm,**row)),file=log)
