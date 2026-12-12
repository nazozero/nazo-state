from pathlib import Path
import json,math,hashlib,statistics
root=Path(__file__).parent
r=root/'hook-repeat'
out={'run':48766764851,'parent':'3207c15d75d926846fde6d3e368d4de81a4dca3d','candidate':'f4bedd2cedeb4b932cc24325eb7142fa1a4f3d0d','panels':{}}
inv=json.loads((r/'evidence-sha256.json').read_text())
absent=[]
for name,receipt in inv.items():
 p=r/name
 if not p.is_file(): absent.append(name); continue
 b=p.read_bytes()
 assert len(b)==receipt['bytes'] and hashlib.sha256(b).hexdigest()==receipt['sha256'],name
assert set(absent)=={role+'/'+name for role in ('parent','candidate') for name in ('server','driver','startup')},absent
out['inventory']={'present_and_verified':len(inv)-len(absent),'unarchived_ELF':absent}
summary=json.loads((r/'analysis/summary.json').read_text())
rows_count=hist_count=0
metrics=['commands_per_second','cpu_ns_per_op','driver_cpu_ns_per_op','p50_us','p99_us','max_us','cold_command_ns','setup_seconds','warmup_seconds','rss_before_kib','rss_after_kib','pss_before_kib','pss_after_kib','driver_rss_before_kib','driver_rss_after_kib','driver_pss_before_kib','driver_pss_after_kib','latency_sample_capacity_bytes']
def equal(a,b): return math.isclose(a,b,rel_tol=1e-11,abs_tol=1e-8)
for name in ('aa-memory','ab-memory'):
 rows=[json.loads(l) for l in (r/name/'runs.jsonl').read_text().splitlines()]
 assert len(rows)==96
 published=next(p for p in summary['panels'] if Path(p['directory']).name==name)
 pcases={(p['path'],p['workload']):p for p in published['cases']}
 ccells={p['cell']:p for p in published['cells']}
 grouped={}
 cells=[]
 for row in rows:
  x=row['result']; n=x['samples']; h=x['latency_histogram_ns_count']
  rows_count+=1; hist_count+=len(h)
  assert row['exit_code']==0 and x['status']=='ok' and x['all_replies_verified'] and x['final_state_verified']
  assert x['seconds']>=1.5 and n>=1000 and x['validated_measured_commands']==n
  assert x['warmup_samples']==x['validated_warmup_commands']==32 and x['validated_cold_commands']==x['cold_samples']==1
  assert x['protocol']=='RESP2' and x['connections']==x['pipeline']==1
  assert row['mode']==x['mode']=='memory'
  if x['path']=='embedded': assert x['mode_verified'] is True and x['driver_pid']==x['target_pid']
  else:
   assert x['tcp_pid_verified_by_info'] is True and row['server_command']
   assert not any(v in row['server_command'] for v in ('--sync','--write','--write-sync'))
  assert h and sum(c for _,c in h)==n and all(c>0 for _,c in h)
  assert all(h[i][0]<h[i+1][0] for i in range(len(h)-1))
  quant={}
  for p in (50,99):
   rank=(n*p+99)//100; acc=0
   for ns,c in h:
    acc+=c
    if acc>=rank: quant[p]=ns/1000; break
  clocks=x['process_cpu_samples_ns']
  values={'commands_per_second':n/x['seconds'],'p50_us':quant[50],'p99_us':quant[99],'max_us':h[-1][0]/1000,
   'cpu_ns_per_op':(clocks['target_after']-clocks['target_before'])/n,
   'driver_cpu_ns_per_op':(clocks['driver_after']-clocks['driver_before'])/n}
  for key,val in values.items(): assert equal(val,x[key]),(name,row['cell'],key,val,x[key])
  assert clocks['target_after']-clocks['target_before']==x['target_cpu_ns']
  assert clocks['driver_after']-clocks['driver_before']==x['driver_cpu_ns']
  for key in ('cold_command_ns','setup_seconds','warmup_seconds','latency_sample_capacity_bytes'): values[key]=x[key]
  for pref,target in (('', ''),('driver_', 'driver_')):
   for when in ('before','after'):
    for m in ('rss','pss'): values[f'{pref}{m}_{when}_kib']=x[f'{target}memory_{when}'][f'{m}_kib']
  stdout=r/name/f"cell-{row['cell']:04d}"/'driver.stdout'
  assert json.loads(stdout.read_text())==x
  for key,val in values.items(): assert equal(val,ccells[row['cell']]['measurements'][key])
  cell={'cell':row['cell'],'block':row['block'],'path':row['path'],'workload':row['workload'],'role':row['role'],'samples':n,'measurements':values}
  cells.append(cell)
  grouped.setdefault((row['path'],row['workload'],row['block']),{})[row['role']]=cell
 cases={}
 for path,workload in sorted({k[:2] for k in grouped}):
  pp=[]; orders=[]
  for block in range(6):
   parent,peer=grouped[(path,workload,block)]['parent'],grouped[(path,workload,block)]['peer']
   ratio={key:peer['measurements'][key]/parent['measurements'][key] for key in metrics}
   published_pair=next(p for p in pcases[(path,workload)]['pairs'] if p['block']==block)
   for key,value in ratio.items(): assert equal(value,published_pair['ratios_peer_over_parent'][key])
   order='AB' if parent['cell']<peer['cell'] else 'BA';orders.append(order)
   pp.append({'block':block,'order':order,'parent_cell':parent['cell'],'peer_cell':peer['cell'],'parent_samples':parent['samples'],'peer_samples':peer['samples'],'ratios':ratio})
  assert orders.count('AB')==orders.count('BA')==3
  stats={}
  for key in metrics:
   values=[p['ratios'][key] for p in pp]
   stats[key]={'median':statistics.median(values),'geometric_mean':math.exp(sum(math.log(v) for v in values)/6),'min':min(values),'max':max(values),'below_one':sum(v<1 for v in values),'above_one':sum(v>1 for v in values)}
   for stat in ('median','geometric_mean','min','max'): assert equal(stats[key][stat],pcases[(path,workload)]['all_rounds'][key][stat])
  gate=all(lo<=stats[key]['median']<=hi for key,lo,hi in [('commands_per_second',.95,1.05),('cpu_ns_per_op',.95,1.05),('p99_us',.85,1.15)])
  cases[path+'/'+workload]={'pairs':pp,'statistics':stats,'declared_AA_median_gate_met':gate if name=='aa-memory' else None}
 out['panels'][name]={'rows':cells,'cases':cases,'runs_sha256':hashlib.sha256((r/name/'runs.jsonl').read_bytes()).hexdigest()}
out['rows_recomputed']=rows_count;out['histogram_entries_recomputed']=hist_count
out['builds']={}
for role in ('parent','candidate'):
 d=json.loads((r/role/'identity.json').read_text())
 out['builds'][role]={k:d[k] for k in ('commit','tree','actual_features','sources_unchanged','source_directory','executables')}
 commands=[json.loads(l) for l in (r/role/'rustc-invocations.jsonl').read_text().splitlines()]
 actual={}
 for command in commands:
  a=command['argv']
  if '--crate-name' not in a:continue
  crate=a[a.index('--crate-name')+1]
  if crate not in ('nazo_state','nazo_state_server'):continue
  if not any(v.startswith('--emit=') and 'link' in v.split('=',1)[1].split(',') for v in a):continue
  flags=[a[i+1] for i,v in enumerate(a) if v=='-C']
  features=sorted(a[i+1].split('=')[1].strip('"') for i,v in enumerate(a) if v=='--cfg' and a[i+1].startswith('feature='))
  assert all(f in flags for f in ('opt-level=3','lto=off','codegen-units=128'))
  assert features==d['actual_features'][crate]
  actual.setdefault(crate,[]).append({'flags':flags,'features':features})
 assert 'nazo_state' in actual and 'nazo_state_server' in actual
 out['builds'][role]['actual_rustc_product_commands']=actual
assert out['builds']['parent']['actual_features']==out['builds']['candidate']['actual_features']
assert out['builds']['parent']['source_directory']==out['builds']['candidate']['source_directory']
(root/'hook-repeat-recomputed.json').write_text(json.dumps(out,indent=2)+'\n')
print(json.dumps({'rows':rows_count,'histogram_entries':hist_count,'inventory':out['inventory']}))
for panel,p in out['panels'].items():
 for name,c in p['cases'].items():
  print(panel,name,json.dumps({k:round(c['statistics'][k]['median'],6) for k in ('commands_per_second','cpu_ns_per_op','p99_us','rss_after_kib','pss_after_kib')}),'AA_gate',c['declared_AA_median_gate_met'])
