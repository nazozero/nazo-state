"""Six fresh-process permutations of two copies of baseline and one candidate."""
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import sys

bins, out = Path(sys.argv[1]), Path(sys.argv[2])
def run(arm, width, n, kind):
    path = bins / (('B' if arm == 'B' else 'A') + '-' + kind)
    r = subprocess.run(['taskset','-c',sys.argv[3],str(path),str(width),str(n)],capture_output=True,text=True,check=True)
    _, reps, ns, p99, p999, alloc = map(int, r.stdout.split())
    return dict(arm=arm, keys=width, operations=reps, elapsed_ns=ns, p99_ns=p99, p999_ns=p999, alloc_or_realloc=alloc,
                kind=kind, sha256=hashlib.sha256(path.read_bytes()).hexdigest())
with out.open('x') as fp:
    for i, order in enumerate(itertools.permutations(('A','AA','B'))):
        for w in [1,2,4,8,16,64]:
            for arm in order:
                print(json.dumps(dict(round=i, **run(arm, w, max(16384, 524288//w), 'time'))), file=fp, flush=True)
    for w in [0,1,2,4,8,16,64]:
        for arm in ('A','B'):
            print(json.dumps(run(arm,w,1000,'alloc')), file=fp, flush=True)
