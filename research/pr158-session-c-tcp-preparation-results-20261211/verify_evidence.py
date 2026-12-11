from pathlib import Path
import hashlib,json,tarfile
root=Path(__file__).resolve().parent
verified=[]
for name in ('artifact-manifest.json','provenance-preparation-manifest.json'):
 m=json.loads((root/name).read_text())
 p=root/m['archive']['path']
 assert p.stat().st_size==m['archive']['bytes']
 assert hashlib.sha256(p.read_bytes()).hexdigest()==m['archive']['sha256']
 with tarfile.open(p,'r:xz') as tf:
  members=tf.getmembers()
  assert len(members)==m['file_count'] and {x.name for x in members}==set(m['files'])
  for item in members:
   assert item.isfile() and not Path(item.name).is_absolute() and '..' not in Path(item.name).parts
   b=tf.extractfile(item).read()
   assert m['files'][item.name]=={'bytes':len(b),'sha256':hashlib.sha256(b).hexdigest()}
 verified.append({'files':m['file_count'],'archive_sha256':m['archive']['sha256']})
print(json.dumps({'verified':True,'archives':verified,'archived_code_executed':False}))
