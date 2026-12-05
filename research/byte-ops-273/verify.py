from pathlib import Path
import tarfile,hashlib,json,gzip,csv,re,subprocess
from collections import Counter
d=Path(__file__).parent
stages=['first','second','third','fourth','fifth','sixth','seventh']
commits='52c2d6b3bebf9122dc30cff16a32c94e5de5eb1f 16022a3b701db85cca87e3fbd2c2ace4bfe3270c 215d98512abde56fa22985bb29710705c82476cc 13c5989cffb91931b7a861fb5b3a1525675fb227 2373a1cdca8072d98559cd9735ae92076b3458ae b138d493cfe8e8e860b59888d60f165c3f654369 eec10ec212e63b21adc2c62f3b54334d9009580c'.split()
def verify():
 result=[]
 for i,(name,sha) in enumerate(zip(stages,commits),1):
  with tarfile.open(d/('src.tgz' if i==1 else 'seventh-ci-src.tgz' if i==7 else name+'-src.tgz')) as t:
   receipt=json.load(t.extractfile('docs/convergence/source-manifest.json'))['files']
   for path,meta in receipt.items():
    raw=t.extractfile(path).read()
    assert len(raw)==meta['bytes'] and hashlib.sha256(raw).hexdigest()==meta['sha256'],(name,path)
   lock=hashlib.sha256(t.extractfile('Cargo.lock').read()).hexdigest()
  with tarfile.open(d/('build.tgz' if i==1 else 'build'+str(i)+'.tgz')) as t:ids={u.name:hashlib.sha256(t.extractfile(u).read()).hexdigest() for u in t.getmembers()}
  ab=list(csv.DictReader((d/name/'absolute.csv').open()))
  pa=list(csv.DictReader((d/name/'pairs.csv').open()))
  assert len(ab)==363 and len(pa)==2102 and all(x['base_status']==x['new_status']=='OK' for x in pa)
  boundaries=[]
  for host in ['gb1','bfk']:
   r=d/name/'raw';z=dict(x.split()[::-1] for x in (r/(host+'-elf.sha')).read_text().splitlines())
   for k in ['abi','new-server']: assert ids[k]==z[k],(k,name)
   boundaries +=[json.loads(l) for l in gzip.open(r/(host+'-boundary.jsonl.gz'),'rt')]
  assert len(boundaries)==12 and all(x['status']=='OK' for x in boundaries)
  f=d/('tests.log' if i==1 else 'tests'+str(i)+'.log')
  log=f.read_text(encoding='utf8',errors='replace')
  # Some harnesses start subprocess tests; totals are per emitted harness summary.
  assert 'test result: FAILED' not in log and len(re.findall(r'test result: ok\.',log))>=10
  result.append(dict(stage=name,source=sha,manifest_files=len(receipt),lock_sha256=lock,elf=ids,correct_pairs=len(pa),boundary_steps=len(boundaries),linux_workspace_test='passed'))
 return result
if __name__=='__main__': print(json.dumps(verify(),indent=2))
