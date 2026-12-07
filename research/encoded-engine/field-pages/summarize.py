import csv,statistics as s,sys
from pathlib import Path
data=list(csv.DictReader(Path(sys.argv[1]).open()))
for shape in ['dense','mixed','large']:
 r={ (m['round'],m['engine'],m['phase']):m for m in data if m['shape']==shape}
 def samples(arm,base,phase,field):
  vals=[]
  for i in sorted(set(k[0] for k in r)):
   if (i,arm,phase) in r and (i,base,phase) in r:
    vals.append(float(r[i,arm,phase][field])/float(r[i,base,phase][field]))
  return vals
 for a in ['page','indexed','cover0','cover12']:
  vals=[s.median(samples(a,'current',p,'wall_ns')) for p in ['load','project','borrow_fields','borrow_wire','resize','thin','sparse_project','take_owned_fields']]
  print(shape,a,*[f'{v:.3f}' for v in vals], 'mem',*[f'{s.median(samples(a,"current",p,"pss_kib")):.3f}' for p in ['load','resize','thin']])
 print('cover12 / native projection',s.median(samples('cover12','native' if shape=='mixed' else 'native64','project','wall_ns')),'cover12 / cover0 ',samples('cover12','cover0','project','wall_ns'))
