import collections,csv,gzip,json,statistics as st
from pathlib import Path
root=Path(__file__).resolve().parent
def readraw(f):
 with gzip.open(f,'rt',encoding='utf-8') as g:return [json.loads(l) for l in g]
rows=[]
for f in sorted((root/'raw').glob('*.jsonl.gz')):
 panel=f.name.split('-')[1].split('.')[0]
 for q in readraw(f):
  x=q.copy();x['panel']=panel;x['cmd']=x.get('cmd',x.get('work'))
  if panel=='offered':
   x['profile']='offered400k';x['contract']='Memory';x['r']+=1
   if 'm' in x:
    v=x.pop('m');x.update(status='OK',qps=v['ops_s'],total=v['ops'],**{k:a for k,a in v.items() if k.endswith('_us')})
   else:x['status']='FAILED'
  if panel=='native':
   x['callers']=x['n'];x['profile']='uniform' if x['distribution']=='uniform' else 'zipf';x['contract']='Memory';x['space']=x['keys']
  if panel=='life':x['profile']='kill-and-reopen';x['callers']=4;x['pipeline']=1
  if x['engine'] in ('nazo','kevy'):x['engine']={'nazo':'Nazo','kevy':'Kevy'}[x['engine']]
  rows.append(x)
def output(file,entries):
 keys=list(dict.fromkeys(k for x in entries for k in x))
 with (root/file).open('w',encoding='utf-8',newline='') as f:
  c=csv.DictWriter(f,keys,lineterminator="\n");c.writeheader();c.writerows(entries)
by=['panel','profile','contract','width','callers','pipeline','space','cmd']
metrics='qps p50_us p95_us p99_us p999_us server_cpu_us client_cpu_us cpu_us server_pss_mib client_pss_mib pss_mib server_rss_mib client_rss_mib rss_mib disk_bytes reopen_ms ready_ms scheduled_p99_us scheduled_p999_us lag_p99_us lag_p999_us'.split()
def group(keys):
 d=collections.defaultdict(list)
 for x in rows:d[tuple(x.get(k) for k in keys)].append(x)
 return d
aggregates=[]
for k,vs in group(by+['engine']).items():
 ok=[x for x in vs if x['status']=='OK']; line=dict(zip(by+['engine'],k),runs=len(vs),passed=len(ok))
 for m in metrics:
  vals=[x[m] for x in ok if x.get(m)!=None]
  if vals:line[m]=round(st.median(vals),6)
 if len(ok)!=len(vs):line['observed_error']=next((v.get('error','') for v in vs if v['status']!='OK'),'')
 aggregates.append(line)
output('absolute.csv',aggregates)
# Always pair within the same host, seed, work definition and reliability setting.
pairs=[]
for k,vs in group(by+['host','r','seed']).items():
 engines={x['engine']:x for x in vs}
 assert len(engines)==len(vs),(k,list(engines))
 n=engines.get('Nazo')
 if not n:continue
 for e,x in engines.items():
  if e=='Nazo':continue
  record=dict(zip(by+['host','r','seed'],k),peer=e,nazo_status=n['status'],peer_status=x['status'])
  for m in metrics:
   for name,row in [('nazo',n),('peer',x)]:
    if row.get(m)!=None:record[name+'_'+m]=round(row[m],6)
  if n.get('qps') and x.get('qps') and n['status']==x['status']=='OK':
   record['paired_qps_ratio']=round(n['qps']/x['qps'],8)
  pairs.append(record)
output('pairs.csv',pairs)
def fmt(n,f):return '—' if n is None else format(n,f)
def tab(head,data):return '| '+' | '.join(head)+' |\n|'+'|'.join('---' for h in head)+'|\n'+'\n'.join('| '+' | '.join(map(str,r))+' |' for r in data)
cmds='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET MIX80 MIX50'.split()
eng=['Nazo','Kevy','KiviDB','Redis','Valkey','DragonflyDB','Garnet','KeyDB','DiceDB']
def get(cmd,engine,**kwargs):
 return next((x for x in aggregates if x['cmd']==cmd and x['engine']==engine and all(x.get(k)==v for k,v in kwargs.items())),{})
def absolute(panel,**kw):
 return tab(['命令']+eng,[[c.replace('_',' ')]+[fmt(get(c,e,panel=panel,**kw).get('qps'),',.0f') for e in eng] for c in cmds])
def shortlist():
 m=[]
 for c in cmds:
  d=get(c,'Nazo',panel='tail');k=get(c,'Kevy',panel='tail');native=dict(panel='native',profile='uniform',width=64,callers=4,space=8192)
  m.append([c.replace('_',' '),fmt(d.get('qps'),',.0f'),fmt(k.get('qps'),',.0f'),fmt(d.get('p99_us'),'.2f'),fmt(d.get('p999_us'),'.2f'),fmt(get(c,'Nazo',**native).get('qps'),',.0f'),fmt(get(c,'Kevy',**native).get('qps'),',.0f')])
 return tab(['命令','Nazo 服务 次/s','Kevy 服务 次/s','Nazo 服务 P99 µs','Nazo 服务 P99.9 µs','Nazo 嵌入 次/s','Kevy 嵌入 次/s'],m)
(root/'SUMMARY.md').write_text('# 命令吞吐与尾延迟\n\nTCP 为 64 B、131,072 键、4 个服务逻辑 CPU、16 连接、关闭 Pipeline。每台 2 轮，每轮 131,072 条命令。嵌入式为 64 B、8,192 键、4 调用者，进程内公开 API。各列为每轮绝对值的中位数。\n\n'+shortlist()+'\n\n## 九款 TCP 服务绝对吞吐（命令/s）\n\n'+absolute('tail')+'\n\n## 单核、单连接 TCP（命令/s）\n\n64 B、4,096 键、每轮 4,096 条命令。\n\n'+absolute('core',profile='single')+'\n\n## 共享热键 TCP（命令/s）\n\n同一键或同一四键组，4 核、16 连接，每轮 8,192 条命令。DEL 等一次性操作只有一个胜者。\n\n'+absolute('hot')+'\n',encoding='utf-8',newline='\n')
den=collections.Counter(x['panel'] for x in rows);ok=collections.Counter(x['panel'] for x in rows if x['status']=='OK')
print([(k,ok[k],v) for k,v in den.items()])
print('absolute',len(aggregates),'pairs',len(pairs))
print(shortlist())
