import itertools,json,subprocess
from pathlib import Path
here=Path(__file__).resolve().parent
with (here/'rows.jsonl').open('x',buffering=1) as out:
    for r,order in enumerate(list(itertools.permutations(('main-a','candidate','main-b')))*2):
        for arm in order:
            ops,cpu,wall=map(int,subprocess.check_output(['taskset','-c','2',str(here/arm),'2000000'],timeout=45).split())
            assert ops==2000000
            print(json.dumps(dict(round=r,arm=arm,ops=ops,cpu_ns=cpu,wall_ns=wall)),file=out)
