from pathlib import Path
import json,csv,statistics as st,collections,itertools,sys,hashlib
p=Path(__file__).parent;rows=[]
engines=['Nazo','Kevy','KiviDB','Redis','Valkey','DragonflyDB','Garnet','KeyDB','DiceDB']
dims=['layer','panel','contract','work','cores','callers','threads','client_cores','width','keys','pipeline','distribution','timing']
metrics=['qps','p50_us','p95_us','p99_us','p999_us','cpu_us','client_cpu_us','total_cpu_us','pss_mib','client_pss_mib','rss_mib','ops','drain_qps','reopen_ms','verified_ms','disk_mib','barrier_ms','planned_p99_us','planned_p999_us']
def write(name,rr):
 rr=list(rr)
 with (p/name).open('w',newline='',encoding='utf-8-sig') as f:
  keys=list(dict.fromkeys(k for x in rr for k in x));w=csv.DictWriter(f,keys);w.writeheader();w.writerows(rr)
def norm(x,panel,layer='TCP'):
 return dict(layer=layer,panel=panel,contract='Memory',work=x.get('work'),cores=x.get('cores'),callers=x.get('callers'),threads=x.get('threads'),client_cores=x.get('client_cores'),width=x.get('width'),keys=x.get('keys'),pipeline=x.get('pipeline'),distribution='',timing='',engine=x.get('engine'),host=x['host'],round=x['r']+1,seed=x['seed'],status='FAIL' if 'error' in x else 'OK',reason=x.get('error',''),qualification='equivalent')
def div(x,d):return x/d if x is not None else None
def perc(r,m,fact=1,suffix=''):
 for a in ('p50','p95','p99','p999'):r[a+'_us']=div(m.get(a+suffix),fact)
def io(r,m):r.update(qps=m['qps'],cpu_us=m['server_us'],client_cpu_us=m['client_us'],pss_mib=m['server_mib'],client_pss_mib=m['client_mib'],ops=m['ops']);perc(r,m)
for h in ['gb1','bfk']:
 def raw(f):
  path=p/h/(f+'.jsonl');return [json.loads(l) for l in path.read_text().splitlines()] if path.exists() else []
 for x in raw('tcp')+raw('supp'):
  r=norm(x,'closed');r.update(keys=x.get('keys',1024),timing='TCP batch' if x['pipeline']>1 else 'TCP request')
  if x['work'] in ('HOTINCR','MGET2','MSET2'):r['qualification']='final state control only'
  if 'm'in x:
   m=x['m'];r.update(qps=m['qps'],ops=m['ops'],cpu_us=m['server_cpu_ns']/m['ops']/1000,client_cpu_us=m['client_cpu_ns']/m['ops']/1000,pss_mib=m['server_pss_post_kib']/1024,client_pss_mib=m['client_pss_post_kib']/1024);perc(r,m)
  rows.append(r)
 for x in raw('offered'):
  r=norm(x,'offered');r.update(keys=1024,timing='400000/s; request and scheduled',threads=16,client_cores=4)
  if 'm'in x:
   m=x['m'];r.update(qps=m['ops_s'],ops=m['ops'],planned_p99_us=m['scheduled_p99_us'],planned_p999_us=m['scheduled_p999_us']);perc(r,m,1,'_us')
  rows.append(r)
 for x in raw('large'):
  for stage in ['fill','get','mix','verify','overwrite','verifyall']:
   r=norm(x,'scale');r.update(work=stage,threads=x['callers'],client_cores=min(4,x['callers']),timing='TCP batch' if x['pipeline']>1 else 'TCP request')
   if stage in x['m']:io(r,x['m'][stage])
   if 'error'in x:r['qualification']='incomplete workload';r['status']='INCOMPLETE' if stage in x['m'] else 'FAIL/SKIP'
   rows.append(r)
 for x in raw('recover'):
  r=norm(x,'reopen');r.update(work='overwrite then SIGKILL/reopen',contract='per-command local ACK; device equivalence unproven',qualification='recovery observation only',timing='TCP request',reopen_ms=x.get('pong_ms'),verified_ms=x.get('verified_ms'),disk_mib=x.get('allocated_mib'))
  if 'write' in x:io(r,x['write'])
  rows.append(r)
 for x in raw(h+'-native'):
  t=x['tool'];a=x['arm'];k=x['cmd'];r=norm(x,t,'Embedded');r.update(work=k,width=x['w'],callers=x['n'],cores=x['n']+(t=='records'),engine='Kevy' if a.startswith('kevy') else 'Nazo',distribution=x['dist'],timing=x['timing'],keys=x.get('keys'))
  if t=='iface' and k in ('mget4','batch4','incr','native_atomic','atomic4'):r['qualification']='distinct API or unqualified concurrency'
  if t=='records':
   r.update(work=k+('/original' if a=='original' else '/field value'),contract='Memory '+x['mode']+' input',keys=65536,timing='full lifecycle');r['qualification']='no equivalent' if a=='original' else 'equivalent'
  if t in ('generic','persist'):
   r.update(contract='each ACK' if x['mode']=='ack' else 'async + final fence',keys=128 if x['dist']=='independent' else 1,qualification='recovery observation only')
  if 'm' in x:
   m=x['m']
   if t=='iface':
    assert m['oracle_passed'] and not m['errors'];r.update(qps=m['operations']*1e9/m['wall_ns'],cpu_us=m['cpu_ns']/m['operations']/1000,ops=m['operations'],pss_mib=div(m['memory_after'].get('pss_kib'),1024),rss_mib=div(m['memory_after'].get('rss_kib'),1024));perc(r,m['api'],1000)
   else:
    if t=='records':assert m['checked']==m['n']==65536
    if t in ('generic','persist'):assert m['verified']>0
    r.update(qps=m['ops_s'],ops=m.get('ops',m.get('n')),cpu_us=div(m.get('cpu_ns_op',m.get('cpu_ns')),1000),pss_mib=div(m.get('pss_kib'),1024),rss_mib=div(m.get('rss_kib'),1024),reopen_ms=div(m.get('reopen_us'),1000),barrier_ms=div(m.get('final_barrier_us'),1000),disk_mib=div(m.get('disk_bytes'),1048576),drain_qps=m.get('drain_ops_s'))
    perc(r,m,1000,'_ns' if t in ('generic','persist') else '')
  rows.append(r)
for r in rows:
 if r.get('cpu_us')!=None:r['total_cpu_us']=r['cpu_us']+(r.get('client_cpu_us') or 0)
def key(r):return tuple(r.get(k) for k in dims)
grp=collections.defaultdict(list)
for r in rows:grp[key(r),r['engine']].append(r)
absolute=[];pairs=[]
for (d,e),rr in grp.items():
 ok=[r for r in rr if r['status']=='OK'];a=dict(zip(dims,d),engine=e,passed=len(ok),attempts=len(rr),hosts=','.join(sorted({r['host'] for r in ok})),qualification=rr[0]['qualification'])
 for m in metrics:
  v=[r[m] for r in ok if r.get(m)!=None];a[m]=st.median(v) if v else None
 absolute.append(a)
 if e=='Nazo' or len(ok)!=len(rr) or a['qualification']!='equivalent':continue
 base=grp.get((d,'Nazo'),[]);index={(r['host'],r['round'],r['seed']):r for r in base if r['status']=='OK' and r['qualification']=='equivalent'}
 if len(index)!=len(base) or set(index)!={(r['host'],r['round'],r['seed']) for r in ok}:continue
 for r in ok:
  ref=index[r['host'],r['round'],r['seed']]
  z=dict(zip(dims,d),competitor=e,host=r['host'],round=r['round'],seed=r['seed'])
  for k in ['qps','p99_us','p999_us','total_cpu_us','pss_mib']:
   z['Nazo_'+k]=ref.get(k);z['other_'+k]=r.get(k)
  pairs.append(z)
write('absolute.csv',absolute);write('rounds.csv',rows);write('paired.csv',pairs);write('failed.csv',[r for r in rows if r['status']!='OK'])
print('observations',len(rows),'cells',len(absolute),'pairs',len(pairs),'statuses',collections.Counter(r['status'] for r in rows))
