#!/usr/bin/env python3
"""Independent recomputation of the fixed C1 campaign; no timings are rerun."""
import csv,hashlib,json,math,pathlib,statistics,sys
root=pathlib.Path(__file__).resolve().parents[1]
results=root/'results'
receipt=json.loads((results/'campaign-receipt.json').read_text())
assert receipt['complete'], 'incomplete campaign'
rows=list(csv.DictReader((results/'runs.csv').open()))
summary=list(csv.DictReader((results/'summary.csv').open()))
keys=['backend','keys','payload_bytes','readers','writers','query','write_pattern','mode','role']
groups={}
for r in rows:groups.setdefault(tuple(r[k] for k in keys),[]).append(r)
checked=0
for s in summary:
 g=groups[tuple(s[k] for k in keys)]
 assert len(g)==int(s['repeats'])==3
 assert sorted(int(x['repeat']) for x in g)==[0,1,2]
 for name,v in s.items():
  if name in keys+['repeats']:continue
  metric,agg=name.rsplit('_',1)
  vals=[float(x[metric]) for x in g if x[metric]!='']
  if not vals:assert v=='';continue
  assert len(vals)==len(g)
  expected={'median':statistics.median,'min':min,'max':max}[agg](vals)
  assert math.isclose(float(v),expected,rel_tol=1e-12,abs_tol=1e-9),(name,v,expected)
  checked+=1
hashof=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
assert hashof(results/'runs.csv')==receipt['runs_sha256']
assert hashof(results/'summary.csv')==receipt['summary_sha256']
assert all(r['pin_ok']=='True' and r['correct']=='True' for r in rows)
assert all(r['status']==0 and not r['stderr'] for r in receipt['runs'])
assert len(rows)==1728 and len(summary)==576 and len(receipt['runs'])==576
byrun={}
for r in rows:
 k=tuple(r[x] for x in ['repeat']+keys[:-1]);byrun.setdefault(k,{})[r['role']]=r
lifecycle=0
for roles in byrun.values():
 assert set(roles)=={'reader','writer','collector'}
 r,w,c=roles['reader'],roles['writer'],roles['collector']
 assert int(w['attempts'])==int(w['operations'])+int(w['failed'])
 if r['mode']=='throughput':
  assert int(r['samples'])==int(w['samples'])==0
  assert r['p999_ns']==w['p999_ns']==''
 if c['backend']=='cut':
  assert int(c['reclaimed_roots'])==int(w['operations'])
  assert int(c['reclaimed_entries'])==int(w['operations'])
  assert int(c['final_pending_roots'])==0
  assert int(c['final_pending_entries'])==int(c['keys'])-1
  lifecycle+=1
out={'complete':True,'binary_sha256':receipt['binary_sha256'],'source_commit':receipt['source_commit'],
     'raw_rows':len(rows),'summary_rows':len(summary),'processes':len(receipt['runs']),
     'independently_recomputed_numeric_cells':checked,'cut_lifecycle_conservation_runs':lifecycle,
     'raw_sha256':hashof(results/'runs.csv'),'summary_sha256':hashof(results/'summary.csv'),
     'all_affinity_and_semantic_checks':True,'all_subprocesses_success':True}
print(json.dumps(out,indent=2))
(results/'c1-audit.json').write_text(json.dumps(out,indent=2)+'\n')
