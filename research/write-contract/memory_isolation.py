#!/usr/bin/env python3
"""Counterfactual after baseline panel: unchanged public Memory API, 6 Latin orders.
Retain all-in-one candidate and independently built adapter without Write monomorphs.
No core changes and no renaming/reordering chosen by performance.
"""
import hashlib,itertools,json,subprocess,tempfile,time
from pathlib import Path
root=Path('/root')
bins={'main':root/'nazo-main5498/target/release/examples/reliability_probe',
      'candidate_all':root/'nazo-write-contract/target/release/examples/reliability_probe',
      'candidate_no_write_adapter':root/'wc-sync-adapter/release/examples/reliability_probe'}
out=root/'write-results/memory-isolation.jsonl'
assert not out.exists()
out.with_suffix('.identity.json').write_text(json.dumps({k:{'path':str(p),'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for k,p in bins.items()},indent=2))
for round_,order in enumerate(itertools.permutations(bins)):
 for mode in order:
  with tempfile.TemporaryDirectory(prefix='wc-memory-',dir=root) as temp:
   cmd=[str(bins[mode]),'memory','write','throughput','4','4096','1048576',str(88021+round_),'1','no',temp+'/db']
   r=subprocess.run(cmd,capture_output=True,text=True,timeout=60)
   row={'round':round_,'source':mode,'command':cmd,'exit':r.returncode}
   if r.returncode==0:row.update(json.loads(r.stdout))
   else:row.update(stdout=r.stdout,stderr=r.stderr)
   with out.open('a') as f:f.write(json.dumps(row)+'\n')
   print(round_,mode,r.returncode,flush=True)
   assert r.returncode==0
