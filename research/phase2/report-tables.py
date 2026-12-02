import json,subprocess,sys,csv,statistics as stat
from pathlib import Path
dest=Path(__file__).resolve().parent;root=Path(sys.argv[1]) if len(sys.argv)>1 else dest/'evidence';tables=[];flat=[]
for d in sorted(root.iterdir()):
 if not (d/'plan.json').exists() or not (d/'rounds.jsonl').exists():continue
 plan=json.loads((d/'plan.json').read_text())
 if 'panel' not in plan or d.name=='phase2-reliability-core':continue
 subprocess.run([sys.executable,str(dest/'summarize.py'),str(d)],check=True,capture_output=True)
 summ=json.loads((d/'summary.json').read_text());rows=summ['cells'];name=d.name.removeprefix('phase2-')
 tables+=['## '+name,'',f"{summ['processes']} processes; errors {summ['failed']}. Separate rate and instrumented tail passes.",'',
 '| workload / callers / keys / bytes | engine | pairs | op/s | CPU ns/op | RSS MiB | PSS MiB | P50 us | P95 us | P99 us | P99.9 us |',
 '|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|']
 for r in sorted([r for r in rows if r['phase']=='rate'],key=lambda x:(str(x['cell']),x['arm'])):
  tail=next((x for x in rows if x['cell']==r['cell'] and x['arm']==r['arm'] and x['phase']=='tail'),None)
  m=r['metrics'];lat=tail['metrics'] if tail else {}
  def val(name,latency=False):
   data=(lat if latency else m).get(name);return data['median'] if data else None
  vals=[val('ops_s'),val('cpu_ns_op'),val('rss_kib'),val('pss_kib'),*[val(p+'_ns',True) for p in ['p50','p95','p99','p999']]]
  divisors=[1,1,1024,1024,1000,1000,1000,1000]
  fm=[('NA' if v is None else f'{v/dv:,.3f}' if i>=2 else f'{v:,.1f}') for i,(v,dv) in enumerate(zip(vals,divisors))]
  tables.append('| '+' / '.join(map(str,r['cell']))+' | '+r['arm']+' | '+str(r['n'])+' | '+' | '.join(fm)+' |')
  flat.append({'panel':name,'workload':json.dumps(r['cell']),'engine':r['arm'],'pairs':r['n'],**dict(zip(['ops_s','cpu_ns_op','rss_kib','pss_kib','p50_ns','p95_ns','p99_ns','p999_ns'],vals)),
      'client_cpu_ns_op':val('client_cpu_ns_op'),'server_cpu_ns_op':val('server_cpu_ns_op'),'tail_samples':val('samples',True),
      'rate_ops_min':m['ops_s']['min'],'rate_ops_max':m['ops_s']['max'],'rate_cpu_min':m['cpu_ns_op']['min'],'rate_cpu_max':m['cpu_ns_op']['max']})
 tables+=['']
(dest/'TABLES.md').write_text('# Current baseline: absolute values\n\nMedians of separate paired processes. Rate CPU includes generator and measurement controller; TCP CPU includes server. RSS/PSS are sampled process/deployment peaks, not engine-only storage. Pxx are instrumented whole public adapter/TCP batch latency. Pipeline32 counts batches (32 GETs each); atomic4/mget4 count four-key operations. Two-pair coverage is exploratory. NA means absent or below the 100,000-sample P99.9 gate. See REPORT.md for semantic qualifications; this is not a composite ranking.\n\n'+'\n'.join(tables))
with (dest/'TABLES.csv').open('w',newline='') as f:
 w=csv.DictWriter(f,fieldnames=flat[0].keys());w.writeheader();w.writerows(flat)
print('absolute rows',len(flat))

