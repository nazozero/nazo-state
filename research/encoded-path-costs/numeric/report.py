import json,sys
from pathlib import Path
from collections import defaultdict
from statistics import median
from math import sqrt
groups=defaultdict(lambda:defaultdict(dict))
for line in open(sys.argv[1]):
 r=json.loads(line); groups[r['case']][r['round']][r['arm']]=r
for case, rounds in groups.items():
 complete=[list(v[k] for k in ['A','A2','B']) for v in rounds.values() if len(v)==3]
 if not complete:continue
 print(case,len(complete),end=' ')
 for metric in ('wall_ns','cpu_ns','p99_batch_ns','after_pss'):
  seq=[z[metric]/sqrt(x[metric]*y[metric]) for x,y,z in complete if x[metric] and y[metric]]
  aa=[y[metric]/x[metric] for x,y,z in complete if x[metric]]
  print(f'{metric}={median(seq):.3f}({sum(v<1 for v in seq)}/{len(seq)}) AA={median(aa):.3f}',end=' ')
 print()
