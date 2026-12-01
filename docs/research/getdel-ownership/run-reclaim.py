"""Full API-through-free CPU and per-value completion control. Arguments: binary, CSV."""
import csv
import fcntl
import itertools
import json
import random
import subprocess
import sys
from pathlib import Path

exe, path = map(Path,sys.argv[1:3])
with path.open('x') as out, open('/tmp/nazo-state-round5-timing.lock','a') as lock:
    writer=None
    for rep in range(5):
        cells=list(itertools.product((sys.argv[3:] or ['nazo','kevy']),[0,4],['central','same','rotate']))
        random.Random(rep+0x42).shuffle(cells)
        for eng,stride,producer in cells:
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for op in (['getdel','hold'] if rep%2==0 else ['hold','getdel']):
                    a=json.loads(subprocess.check_output([exe,eng,op,producer,'524288',str(stride),'1,2,3,4','0'],timeout=60))
                    assert a['verified']==524288 and a['samples']==a['release_samples']==(131072 if stride else 0)
                    if stride: assert a['release_p999']>=a['p999']
                    row={'rep':rep,**{k:v for k,v in a.items() if not isinstance(v,dict)}}
                    for point in ('before','retained_memory','after'):
                        for m in ('rss_kib','pss_kib'): row[point+'_'+m]=a[point][m]
                    if writer is None: writer=csv.DictWriter(out,list(row)); writer.writeheader()
                    writer.writerow(row); out.flush()
            finally: fcntl.flock(lock,fcntl.LOCK_UN)
