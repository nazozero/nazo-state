import csv,collections,gzip,json,sys
from pathlib import Path
e=Path(sys.argv[1])
groups=collections.defaultdict(dict)
for f in sorted((e/'raw').glob('*-focus.jsonl.gz')):
 for l in gzip.open(f,'rt'):
  r=json.loads(l);k=tuple(r[q] for q in ['cmd','n','width','space','host','r','seed','ops']);assert r['arm'] not in groups[k];groups[k][r['arm']]=r
rows=[]
for k,arms in groups.items():
 r=dict(zip(['cmd','n','width','space','host','r','seed','ops'],k));rows.append(r)
 for a,x in arms.items():r[a+'_qps']=x['qps'];r[a+'_cpu_us']=x['cpu_us']
 for a in arms:
  if a!='new':r['new_over_'+a]=arms['new']['qps']/arms[a]['qps']
with (e/'focus-pairs.csv').open('w',newline='') as out:
 writer=csv.DictWriter(out,list(rows[0]),lineterminator='\n');writer.writeheader();writer.writerows(rows)
