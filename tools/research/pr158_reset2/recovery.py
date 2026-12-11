"""Build a verifiable source-object and locked-dependency recovery artifact."""
from pathlib import Path
import hashlib,json,os,subprocess,tarfile,tempfile,time

ROOT=Path.cwd()
OUT=ROOT.parent/'reset2-recovery'
OUT.mkdir(exist_ok=False)
HEADS={
 'main':'6b95449d493b72690265a5ec23ec0c7dcad1bf8e',
 'pr':'ff77e624151ad976ce7ef4440fe2a95b3e96c507',
 'baseline_pr':'3207c15d75d926846fde6d3e368d4de81a4dca3d',
 'worker':'b4778fa5ef1e56a2c4c827c92e63573709d945a0',
 'bootstrap':'ce3f284a4deaa62acdb82c5ff1a81b51150357c2',
 'optional_lua':'777b34d41a4ee76b7d3711656dc305e1cc6705f5',
 'search_catalog':'6b45cb85a4bdba3cd6c51759e7a454d069b81c27',
 'reduced_search':'4afef58b7b8839672bf6a81390442d1f25080bc4',
 'checkpoint':'4089e4094d7d6ccc3a5553e32a98f948e9328bc6',
 'helpers':'bf6e5fc93d5319d31448ca280ddca039ebcfb3fd',
}
def git(*args,input=None):
 return subprocess.check_output(['git','-C',str(ROOT),*args],input=input)
def sha(p):
 with p.open('rb') as stream:return hashlib.file_digest(stream,'sha256').hexdigest()
HEADS['recovery_workflow']=git('rev-parse','HEAD').decode().strip()
objects=set()
refs={}
for label,revision in HEADS.items():
 assert git('rev-parse',revision+'^{commit}').decode().strip()==revision
 tree=git('rev-parse',revision+'^{tree}').decode().strip()
 objects.update([revision,tree])
 for row in git('ls-tree','-r','-t','-z',tree).split(b'\0'):
  if not row:continue
  meta,path=row.split(b'\t',1)
  mode,kind,oid=meta.decode().split()
  assert kind in ('tree','blob')
  objects.add(oid)
 refs[label]=dict(commit=revision,tree=tree)
pack=OUT/'sources.pack'
with pack.open('xb') as dest:
 subprocess.run(['git','-C',str(ROOT),'pack-objects','--stdout','--compression=6'],
                input=('\n'.join(sorted(objects))+'\n').encode(),stdout=dest,check=True)
subprocess.run(['git','index-pack',str(pack)],check=True,stdout=(OUT/'index-pack.log').open('w'))
# Only complete selected trees and their exact root commits are packed.
# Their ancestor histories are deliberately not claimed to be present.
record=dict(schema='pr158-source-recovery-reset2-v1',complete=False,refs=refs,
            git_history_complete=False,shallow_boundaries=sorted(set(HEADS.values())),
            object_count=len(objects),pack_sha256=sha(pack),pack_bytes=pack.stat().st_size,
            rustc=subprocess.check_output(['rustc','-Vv'],text=True),started_unix=time.time(),
            statement='Restore exact published source trees and locked dependencies. No missing local experiment, result or unpushed commit is reconstructed by this artifact.')
with tempfile.TemporaryDirectory(prefix='pr158-vendor-') as temp:
 temp=Path(temp)
 for label in ('main','pr'):
  source=temp/label
  source.mkdir()
  with subprocess.Popen(['git','-C',str(ROOT),'archive',HEADS[label]],stdout=subprocess.PIPE) as producer:
   with tarfile.open(fileobj=producer.stdout,mode='r|') as archive:
    for member in archive:
     target=(source/member.name).resolve()
     assert target.is_relative_to(source.resolve())
     assert member.isfile() or member.isdir()
     archive.extract(member,source,filter='data')
   producer.stdout.close()
   assert producer.wait()==0
 command=['cargo','vendor','--locked','--versioned-dirs','--manifest-path',str(temp/'pr'/'Cargo.toml'),
          '--sync',str(temp/'main'/'Cargo.toml'),str(OUT/'vendor')]
 with (OUT/'vendor-config.toml').open('w') as log,(OUT/'vendor.log').open('w') as errors:
  subprocess.run(command,cwd=temp/'pr',stdout=log,stderr=errors,check=True)
 record['vendor_command']=command
 record['vendor_sources']={label:{'commit':HEADS[label],'cargo_lock_sha256':sha(temp/label/'Cargo.lock'),
                                 'cargo_toml_sha256':sha(temp/label/'Cargo.toml')} for label in ('main','pr')}
record['complete']=True
record['finished_unix']=time.time()
(OUT/'recovery.json').write_text(json.dumps(record,indent=2)+'\n')
inventory=[]
for p in sorted(OUT.rglob('*')):
 if not p.is_file():continue
 assert not p.is_symlink()
 inventory.append(dict(path=str(p.relative_to(OUT)),bytes=p.stat().st_size,sha256=sha(p)))
(OUT/'inventory.json').write_text(json.dumps(inventory,indent=2)+'\n')
archive=ROOT.parent/'pr158-reset2-recovery.tar.gz'
with tarfile.open(archive,'w:gz',compresslevel=6) as tar:
 for p in sorted(OUT.rglob('*')):
  if p.is_file():tar.add(p,arcname='recovery/'+str(p.relative_to(OUT)),recursive=False)
receipt=dict(complete=True,sha256=sha(archive),bytes=archive.stat().st_size,files=len(inventory)+1,
             object_count=len(objects),published_refs=refs)
(ROOT.parent/'pr158-reset2-recovery-archive.json').write_text(json.dumps(receipt,indent=2)+'\n')
print(json.dumps(receipt,indent=2))

