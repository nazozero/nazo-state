from pathlib import Path
import csv,sys,statistics,collections
d=Path(__file__).parent/sys.argv[1]
read=lambda f:list(csv.DictReader((d/f).open()))
p=read('pairs.csv');a=read('absolute.csv')
out=[];k=lambda x:tuple(x[k] for k in ('panel','profile','cmd','width','n','cores','space','pipe'))
for row in a:
 if int(row['pairs'])<5 or not row['ratio_qps'] or float(row['ratio_qps'])>=.95 or row['cmd']=='PERSIST':continue
 group=[x for x in p if k(x)==k(row)]
 for host in ('gb1','bfk'):
  g=[x for x in group if x['host']==host]
  if not g:continue
  cells={}
  for key in ('qps','cpu_us','server_cpu_us','client_cpu_us','p50_us','p99_us'):
   vals=[float(v['ratio_'+key]) for v in g if v.get('ratio_'+key)]
   if vals:cells[key]=round(statistics.median(vals),4)
  out.append([*k(row)[:5],host,len(g),cells])
for v in out:print(*v)

