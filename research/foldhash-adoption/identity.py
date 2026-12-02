import hashlib,json,os,platform,subprocess,tomllib
from pathlib import Path
here=Path(__file__).resolve().parent;root=here.parents[1]
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def cmd(x):
 try:
  r=subprocess.run(x,text=True,capture_output=True);return {'command':x,'exit':r.returncode,'stdout':r.stdout,'stderr':r.stderr}
 except FileNotFoundError as e:return {'command':x,'unavailable':str(e)}
lock=tomllib.loads((here/'harness/Cargo.lock').read_text());packages=[]
for p in lock['package']:
 if p['name'] not in ['foldhash','kevy-embedded','kevy-hash','kevy-map','kevy-store','hashbrown']:continue
 caches=list((Path.home()/'.cargo/registry/cache').glob('*/'+p['name']+'-'+p['version']+'.crate'))
 sources=list((Path.home()/'.cargo/registry/src').glob('*/'+p['name']+'-'+p['version']))
 row=dict(p)
 if caches:row['cached_archive_sha256']=sha(caches[0]);assert row['cached_archive_sha256']==p['checksum']
 if sources:
  row['files']={str(f.relative_to(sources[0])):sha(f)for f in sources[0].rglob('*')if f.is_file() and f.name!='.cargo-ok'}
 packages.append(row)
elfs=[here/'harness/target/release/hash-adoption',here/'service/target/release/hash-research-server',Path('/root/hash96-alloc-target/release/hash-adoption')]
result={'production_commit':'1be418ac11b1df90e8291968b74f0a56ea16e70f','root_lock':sha(root/'Cargo.lock'),'source_files':{str(f.relative_to(root)):sha(f)for d in [root/'src',root/'crates/nazo-state-server/src']for f in d.rglob('*.rs')},'harness_files':{str(f.relative_to(here)):sha(f)for d in [here/'harness/src',here/'service/src']for f in d.rglob('*.rs')},'packages':packages,'elfs':{str(p):sha(p)for p in elfs if p.exists()},'rustc':cmd(['rustc','-Vv']),'affinity':sorted(os.sched_getaffinity(0)),'uname':platform.uname()._asdict(),'topology':cmd(['lscpu','-p=CPU,CORE,SOCKET,NODE']),'pmu':cmd(['perf','stat','-e','cycles,instructions','true'])}
print(json.dumps(result,indent=2))
