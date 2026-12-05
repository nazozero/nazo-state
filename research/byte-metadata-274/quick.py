import json,sys,statistics as s
from collections import defaultdict
a=defaultdict(dict)
for path in sys.argv[1:]:
 for line in open(path):
  x=json.loads(line);a[x['case'],path,x['r']][x['arm']]=x['qps']
for c in dict.fromkeys(k[0] for k in a):
 p=[(v.get('base',v.get('nazo')),v.get('new',v.get('bytes'))) for (k,h,r),v in a.items() if k==c and len(v)==2]
 if p: print(c,len(p),round(s.median(b/a for a,b in p),4),round(s.median(x for x,y in p)),round(s.median(y for x,y in p)))
