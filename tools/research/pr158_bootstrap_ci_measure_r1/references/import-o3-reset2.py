"""Import immutable CI product bytes; this performs no product experiment."""
from pathlib import Path, PurePosixPath
import hashlib,json,tarfile,shutil,platform,time

ROOT=Path(__file__).resolve().parent/'artifacts'
PLANS={
 'main':('main','6b95449d493b72690265a5ec23ec0c7dcad1bf8e','bf6e5fc93d5319d31448ca280ddca039ebcfb3fd',48792679516),
 'head':('head','ff77e624151ad976ce7ef4440fe2a95b3e96c507','bf6e5fc93d5319d31448ca280ddca039ebcfb3fd',48792679516),
 'bootstrap':('head','ce3f284a4deaa62acdb82c5ff1a81b51150357c2','683023314c9de7917f26d11028631982b12a8d9d',48801968337),
}
def sha(p):
 with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
receipts=[]
for label,(role,source,harness,run) in PLANS.items():
 container=ROOT/label
 packed=container/f'artifact-{role}.tar.gz'
 a=json.loads((container/f'artifact-{role}.archive.json').read_text())
 assert a['complete'] and a['role']==role and a['archive_policy']=='quiescent_build_and_logs'
 assert a['sha256']==sha(packed) and a['bytes']==packed.stat().st_size
 dest=container/'extracted-r2';dest.mkdir(exist_ok=False)
 with tarfile.open(packed,'r:gz') as tar:
  members=tar.getmembers();names=[m.name for m in members]
  assert len(names)==len(set(names))
  inventory=json.loads(tar.extractfile(role+'/inventory.json').read())
  expected={role+'/'+row['path']:row for row in inventory['files']}
  assert len(expected)==len(inventory['files'])
  assert inventory['complete'] and inventory['role']==role
  assert set(names)==set(expected)|{role+'/inventory.json'}
  for m in members:
   p=PurePosixPath(m.name)
   assert m.isfile() and not p.is_absolute() and '..' not in p.parts
   target=dest/m.name;assert target.resolve().is_relative_to(dest.resolve())
   target.parent.mkdir(parents=True,exist_ok=True)
   with tar.extractfile(m) as src,target.open('xb') as sink:shutil.copyfileobj(src,sink)
   if m.name in expected:
    row=expected[m.name]
    assert row['bytes']==target.stat().st_size and row['sha256']==sha(target)
   target.chmod(0o755 if m.mode&0o111 else 0o644)
 base=dest/role
 ci=json.loads((base/'ci-execution.json').read_text())
 assert ci==json.loads((container/f'artifact-{role}'/'ci-execution.json').read_text())
 assert ci['actual_head']==ci['expected_head']==source and ci['harness_head']==harness
 assert ci['complete'] and ci['exit_code']==0 and not ci['timed_out']
 assert ci['build_artifacts_quiescent'] and not ci['product_benchmarks_executed']
 assert '0ef1bc386059596dada8fb65b50425aab2ea637a' in ci['compiler']
 assert '2.39' in ci['system_runtime']['glibc']
 manifest=base/'build'/'manifest.json';assert sha(manifest)==ci['manifest_sha256']
 m=json.loads(manifest.read_text());assert m['complete']
 if label!='main':
  assert m['builder_kind']=='single-normal-cargo-recovery-r3'
  assert m['normal_libraries']==m['linked_artifact_identities_after']
  for key in ('base_manifest','preclean_receipt','controls_manifest'):
   p=base/'build'/Path(m[key+'_path']).name
   assert sha(p)==m[key+'_sha256']
  rows=m['base']['artifacts']['normal']
  assert all(not row['profile']['test'] for row in rows)
  selected=[r for r in rows if r['target']['name'] in ('nazo_state','nazo_state_server','nazo-state-server') and r['target']['kind'] in (['lib'],['bin'])]
  assert len(selected)==3
  for r in selected:
   assert r['profile']['opt_level']=='3' and r['profile']['debuginfo']==1
   assert not r['profile']['debug_assertions'] and not r['fresh']
 for binary in m['binaries'].values():
  p=base/'build'/Path(binary['path']).name
  assert sha(p)==binary['sha256']
  assert p.stat().st_size==expected[role+'/build/'+p.name]['bytes']
  if 'bytes' in binary:assert p.stat().st_size==binary['bytes']
 receipts.append(dict(label=label,source=source,run_id=run,harness=harness,archive_sha256=sha(packed),
                      manifest_sha256=sha(manifest),files_verified=len(expected),root=str(base),
                      binaries=m['binaries'],complete=True,product_executions=0))
out=dict(schema='pr158-reset2-o3-import-v2',complete=True,host=platform.uname()._asdict(),
         imported_at=time.time(),products=receipts,scope='Byte identities and captured normal CI build provenance. No new correctness or performance execution.')
(ROOT/'import-receipt.json').write_text(json.dumps(out,indent=2)+'\n')
print(json.dumps([{k:v for k,v in r.items() if k!='binaries'} for r in receipts],indent=2))
