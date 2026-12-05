import csv,json,statistics as st
from pathlib import Path
from collections import defaultdict
D=Path(__file__).resolve().parent
def dump(path,rows):
 with path.open('w',newline='') as f:
  w=csv.DictWriter(f,list(dict.fromkeys(k for row in rows for k in row)),lineterminator='\n');w.writeheader();w.writerows(rows)
def load(name):
 groups=defaultdict(dict)
 for f in sorted(D.glob('*-'+name+'.jsonl')):
  for l in f.read_text().splitlines():
   x=json.loads(l);k=x['case'],x['host'],x['r'];assert x['arm'] not in groups[k];groups[k][x['arm']]=x
 return groups
def summarize(name):
 g=load(name); rows=[]; med=st.median
 for (case,host,r),arms in sorted(g.items()):
  o=dict(case=case,host=host,r=r)
  for a,x in arms.items():
   for k,v in x.items():
    if k not in ['host','case','r','arm']:o[a+'_'+k]=v
  for a in arms:
   for b in arms:
    if a!=b:o[a+'_over_'+b]=arms[a]['qps']/arms[b]['qps']
  rows.append(o)
 dump(D/(name+'-pairs.csv'),rows)
 for case in sorted({k[0] for k in g}):
  xs=[x for k,x in g.items() if k[0]==case]
  a,b=list(sorted(xs[0]))[:2]
  print(case,len(xs),*[round(med(x[z]['qps'] for x in xs)) for z in [a,b]],*[round(med(x[b]['qps']/x[a]['qps'] for x in xs if h is None or x[a]['host']==h),4) for h in [None,'gb1','bfk']])
 return g
if __name__=='__main__':
 import sys
 g=summarize(sys.argv[1])
 if sys.argv[1]=='order':
  out=[]
  for a,b in [('native-pre0','native-pre1'),('tcp-pre0-gap0','tcp-pre1-gap0'),('tcp-pre0-gap1','tcp-pre1-gap1'),('tcp-pre0-gap0','tcp-pre0-gap1'),('tcp-pre1-gap0','tcp-pre1-gap1')]:
   for k,base in g.items():
    if k[0]!=a:continue
    y=g[b,*k[1:]]
    m=lambda e:e['new']['qps']/e['base']['qps']
    out.append(dict(treatment=b,control=a,host=k[1],r=k[2],control_ratio=m(base),treated_ratio=m(y),effect=m(y)/m(base)))
   q=[z for z in out if z['treatment']==b and z['control']==a];print('effect',a,b,round(st.median(z['effect'] for z in q),4),[round(st.median(z['effect'] for z in q if z['host']==h),4) for h in ['gb1','bfk']])
  dump(D/'interactions.csv',out)
