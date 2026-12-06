import json, subprocess
from pathlib import Path
here=Path(__file__).resolve().parent
with (here/'shrink.jsonl').open('x',buffering=1) as out:
    for r in range(6):
        for arm in (('hold','trim') if r%2==0 else ('trim','hold')):
            nums=list(map(int,subprocess.check_output(['taskset','-c','2',str(here/'shrink-factor'),arm],timeout=90).split()))
            keys='pre_pss_kib post_pss_kib maintenance_ns refill_ns refill_pss_kib'.split()
            print(json.dumps(dict(round=r,arm=arm,**dict(zip(keys,nums,strict=True)))),file=out)
