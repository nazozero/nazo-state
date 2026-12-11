"""Produce local path views without modifying any original CI record or binary."""
from pathlib import Path
import copy,hashlib,importlib.util,json,os,sys
ROOT=Path(__file__).resolve().parents[1]
ART=ROOT/'recovery/artifacts'
H=ROOT/'worktrees/helpers/tools/research/pr158_service_build_r3'
sys.path.insert(0,str(H));import common
def sha(p):
 with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def write(p,data):p.write_text(json.dumps(data,indent=2,sort_keys=True)+'\n')
products=json.loads((ART/'import-receipt.json').read_text())['products']
result=[]
for product in products:
 base=Path(product['root'])/'build';original=base/'manifest.json'
 m=json.loads(original.read_text());changes=[]
 def binaries(data):
  for key,entry in data['binaries'].items():
   old=entry['path'];new=base/Path(old).name
   assert sha(new)==entry['sha256']
   assert os.access(new,os.X_OK)
   entry['path']=str(new);changes.append(dict(field='binaries.'+key+'.path',old=old,new=str(new)))
 binaries(m)
 if product['label']!='main':
  assert m['source_hashes']==common.hashes()
  controls_old=base/'controls-manifest.json';controls=json.loads(controls_old.read_text());binaries(controls)
  controls_new=base/'local-controls-manifest.json';write(controls_new,controls)
  changes.append(dict(field='controls_manifest_sha256',old=m['controls_manifest_sha256'],new=sha(controls_new)))
  for key in ('base_manifest','preclean_receipt','controls_manifest'):
   old=m[key+'_path'];new=controls_new if key=='controls_manifest' else base/Path(old).name
   m[key+'_path']=str(new);changes.append(dict(field=key+'_path',old=old,new=str(new)))
  m['controls_manifest_sha256']=sha(controls_new)
 local=base/'local-manifest.json';write(local,m)
 if product['label']!='main':common.check_manifest(local)
 result.append(dict(label=product['label'],original_path=str(original),original_sha256=sha(original),
                    local_path=str(local),local_sha256=sha(local),changes=changes,
                    controls_manifest_path=str(base/'local-controls-manifest.json') if product['label']!='main' else str(local)))
write(ART/'local-path-views.json',dict(schema='pr158-reset2-local-path-views-v1',complete=True,
       policy='Only executable and companion record paths are localized; resulting record hashes are explicit. All original CI bytes remain unchanged.',
       source_hashes=common.hashes(),product_executions=0,products=result))
print(json.dumps([{k:r[k] for k in ('label','local_path','controls_manifest_path')} for r in result],indent=2))
