import csv,sys,math
from collections import defaultdict
from statistics import median
from pathlib import Path
data=defaultdict(lambda:defaultdict(dict))
for r in csv.DictReader(open(sys.argv[1])):
 data[(r["mode"],int(r["width"]))][r['round']][r["variant"]]=(int(r["ns"])/int(r['n']),int(r["cpu_ns"])/int(r['n']))
for key,rs in data.items():
 a=[list(v[k][1] for k in ['a','b','c']) for v in rs.values() if len(v)==3]
 if a: print(key,len(a), "cpu %.2f->%.2f; C/A %.3f B/A %.3f faster=%d/%d"%(median(math.sqrt(x*y) for x,y,z in a),median(z for x,y,z in a),median(z/math.sqrt(x*y) for x,y,z in a),median(y/x for x,y,z in a),sum(z<math.sqrt(x*y) for x,y,z in a),len(a)))
