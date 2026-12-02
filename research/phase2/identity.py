"""Verify immutable production files and exact registry inputs after measurement."""
import hashlib,json,os,subprocess,tomllib,tarfile
from pathlib import Path
from run import ROOT,HERE,sha
manifest=json.loads((ROOT/'docs/convergence/source-manifest.json').read_text())['files']
production_bad=[p for p,v in manifest.items() if sha(ROOT/p)!=v['sha256']]
registry=[]
for lock in [ROOT/'Cargo.lock',HERE/'harness/Cargo.lock']:
 for pkg in tomllib.loads(lock.read_text())['package']:
  if not pkg.get('source','').startswith('registry+'):continue
  dirs=list(Path('/root/.cargo/registry/src').glob('*/'+pkg['name']+'-'+pkg['version']))
  if not dirs:registry.append({'lock':str(lock),'name':pkg['name'],'version':pkg['version'],'state':'not downloaded on this host'});continue
  d=dirs[0];archives=list(Path('/root/.cargo/registry/cache').glob('*/'+pkg['name']+'-'+pkg['version']+'.crate'))
  if not archives:registry.append({'name':pkg['name'],'version':pkg['version'],'state':'archive unavailable'});continue
  archive=archives[0];bad=[];count=0
  with tarfile.open(archive) as tar:
   for f in tar:
    if not f.isfile():continue
    rel=Path(*Path(f.name).parts[1:]);expected=hashlib.sha256(tar.extractfile(f).read()).hexdigest();count+=1
    if not (d/rel).is_file() or sha(d/rel)!=expected:bad.append(str(rel))
  registry.append({'lock':str(lock),'name':pkg['name'],'version':pkg['version'],'checksum':pkg['checksum'],'manifest_checksum':sha(archive),'files_checked':count,'bad_files':bad})
exes={}
for p in [ROOT/'target/release/nazo-state-server',ROOT/'target/release/examples/reliability_probe',*[HERE/'harness/target/release'/n for n in ['phase2-interface','phase2-native','phase2-native-diagnostic','phase2-open']]]:
 if p.is_file():exes[str(p)]={'sha256':sha(p),'bytes':p.stat().st_size,'elf_notes':subprocess.run(['readelf','-n',str(p)],text=True,capture_output=True).stdout}
result={'production_head':subprocess.check_output(['git','-C',str(ROOT),'rev-parse','HEAD'],text=True).strip(),
 'production_manifest_sha256':sha(ROOT/'docs/convergence/source-manifest.json'),'production_files_checked':len(manifest),'production_mismatches':production_bad,
 'lock_sha256':sha(ROOT/'Cargo.lock'),'harness_lock_sha256':sha(HERE/'harness/Cargo.lock'),'rustc':subprocess.check_output(['rustc','+1.100.0','-Vv'],text=True),
 'flags':{k:os.environ.get(k) for k in ['RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','CARGO_PROFILE_RELEASE_LTO','CARGO_PROFILE_RELEASE_CODEGEN_UNITS']},
 'libc_version':subprocess.run(['ldd','--version'],text=True,capture_output=True).stdout.splitlines()[0],
 'registry':registry,'elf':exes}
Path('/root/phase2-final-identity.json').write_text(json.dumps(result,indent=2)+'\n')
assert not production_bad
assert all(not p.get('bad_files') and p.get('checksum')==p.get('manifest_checksum') for p in registry if 'checksum' in p)
print(json.dumps({'files':len(manifest),'mismatches':production_bad,'registry_records':len(registry),'elf':{k:v['sha256'] for k,v in exes.items()}}))
