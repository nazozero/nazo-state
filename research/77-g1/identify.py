"""Compare detached packed Git inputs and the corrected manifest independently."""
import hashlib,json,subprocess,sys
from pathlib import Path
f,c,correct,tf,tc,work=map(Path,sys.argv[1:])
def run(*a,cwd=None):return subprocess.check_output(a,cwd=cwd,text=True).strip()
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
manifest=Path('docs/convergence/source-manifest.json')
def snapshot(p):
    paths=run('git','ls-files',cwd=p).splitlines()
    values={k:{'sha256':sha(p/k),'bytes':(p/k).stat().st_size} for k in paths if k!=str(manifest)}
    indexed=json.loads((p/manifest).read_bytes())['files']
    return dict(commit=run('git','rev-parse','HEAD',cwd=p),tree=run('git','rev-parse','HEAD^{tree}',cwd=p),parent=run('git','rev-parse','HEAD^',cwd=p),dirty=run('git','status','--porcelain',cwd=p),manifest_sha256=sha(p/manifest),tracked_inputs=len(values),frozen_manifest_mismatches=sorted(k for k in values.keys()|indexed.keys() if values.get(k)!=indexed.get(k)),locks={k:sha(p/k) for k in paths if k.endswith('Cargo.lock')},delta=run('git','diff','--name-only','HEAD^','HEAD',cwd=p).splitlines()),values
F,_=snapshot(f);C,actual=snapshot(c);fixed=json.loads(correct.read_bytes())['files']
assert F['commit']=='c0e4b1f21f1eb214c9b0a956e886fdca0f468d61' and C['commit']=='726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63'
assert C['parent']==F['commit'] and actual==fixed and F['locks']==C['locks']
assert not F['dirty'] and not C['dirty'] and not F['frozen_manifest_mismatches'] and C['delta']==C['frozen_manifest_mismatches']
pinned={p.name:sha(p) for p in [tf/'release/libnazo_state.rlib',tc/'release/nazo-state-server',work/'resource',work/'native',work/'gate.so']}
test={p.name:sha(p) for p in (tf/'release').rglob('owned_many_durable-*') if p.is_file() and p.stat().st_mode&0o111}
print(json.dumps(dict(F=F,C=C,corrected_manifest_sha256=sha(correct),corrected_paths_equal=len(fixed),rustc=run('rustc','+1.100.0','-vV'),cargo=run('cargo','+1.100.0','-V'),elf_and_rlib_sha256=pinned,author_fault_driver_test_ELF=test,core_default_tree=run('cargo','+1.100.0','tree','--locked','--offline','-p','nazo-state','--no-default-features','-e','normal',cwd=f),server_tree=run('cargo','+1.100.0','tree','--locked','--offline','-p','nazo-state-server','-e','normal',cwd=c),host=run('uname','-srm')),indent=2))
