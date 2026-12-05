import json,pathlib,collections,statistics as st,csv,gzip,sys
D=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else pathlib.Path(__file__).parent
rows=[]; commands='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split()
for f in sorted((D/'raw').glob('*.jsonl.gz')):
 name=f.name.split('-');panel=name[1].split('.')[0]
 if panel not in ('tcp','embedded','hot','offer','boundary','size'):continue
 with (gzip.open(f,'rt') if f.suffix=='.gz' else f.open()) as file:
  for l in file:
   x=json.loads(l)
   if panel=='boundary':continue
   if panel=='hot': x.update(panel='hot',arm=x['engine'],n=x['callers'],cores=x['server_cores'],pipe=x['pipeline'])
   if panel=='offer':
    m=x.get('m',{});x.update(m);x.update(panel='offer',arm=x['engine'],cmd=x['work'],profile='paced400k',n=x['callers'],space=1024,pipe=1,qps=m.get('ops_s'),status='FAILED' if 'error' in x else 'OK')
   rows.append(x)
keys='panel profile cmd width n cores space pipe'.split()
ms='qps p50_us p95_us p99_us p999_us server_cpu_us client_cpu_us cpu_us server_pss_mib client_pss_mib pss_mib server_rss_mib client_rss_mib rss_mib lag_p99_us scheduled_p99_us scheduled_p999_us'.split()
def dump(name,a):
 with (D/name).open('w',newline='') as f:
  w=csv.DictWriter(f,list(dict.fromkeys(k for x in a for k in x)),lineterminator='\n');w.writeheader();w.writerows(a)
group=collections.defaultdict(dict)
for x in rows:
 k=tuple(x[q] for q in keys+['host','r','seed']);assert x['arm'] not in group[k];group[k][x['arm']]=x
agg=collections.defaultdict(list);pairs=[]
for ks,ab in group.items():
 assert len(ab)==2,ks
 a,b=ab['base'],ab['new'];p=dict(zip(keys+['host','r','seed'],ks),base_status=a['status'],new_status=b['status'])
 for m in ms:
  if a.get(m) is not None and b.get(m) is not None:
   p['base_'+m]=a[m];p['new_'+m]=b[m]
   if a[m]:p['ratio_'+m]=b[m]/a[m]
 pairs.append(p);agg[ks[:len(keys)]].append(p)
summary=[]
for k,ps in agg.items():
 row=dict(zip(keys,k),pairs=len(ps),correct=sum(v['new_status']==v['base_status']=='OK' for v in ps))
 for m in ms:
  for pref in ('base','new','ratio'):
   field=pref+'_'+m;val=[x[field] for x in ps if field in x]
   if val:row[field]=st.median(val)
 vals=[x['ratio_qps'] for x in ps if 'ratio_qps' in x]
 if vals:row.update(wins=sum(x>1 for x in vals),min_ratio=min(vals),max_ratio=max(vals))
 summary.append(row)
dump('pairs.csv',pairs);dump('absolute.csv',summary)
def find(panel,prof,cmd,n=4,w=64):
 return next(x for x in summary if (x['panel'],x['profile'],x['cmd'],x['n'],x['width'])==(panel,prof,cmd,n,w))
for cmd in commands:
 t=find('tcp','tail',cmd,16);e=find('embedded','uniform-default',cmd)
 print(cmd,*[f"{z[s+'qps']:,.0f}" for z in (t,e) for s in ('base_','new_')],round(t['ratio_qps'],3),round(e['ratio_qps'],3))
for panel,prof,cmd,n,w in [('tcp','million','GET',16,64),('tcp','512K','MGET',4,524288),('embedded','uniform-default','GETDEL',4,16384),('tcp','tail','MGET',16,64),('offer','paced400k','SETEX',16,4096)]:
 x=find(panel,prof,cmd,n,w);print('extra',prof,cmd, {k:round(x[k],3) for k in ('base_qps','new_qps','wins','pairs','base_server_pss_mib','new_server_pss_mib','base_p99_us','new_p99_us','ratio_qps') if k in x})
print('counts',len(rows),len(pairs),len(summary))
