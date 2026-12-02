"""Verify every production input against the fixed Git refs, and both observer trees."""
from pathlib import Path
import hashlib,json,subprocess,sys

run=Path(__file__).resolve().parent.parent
repo=sys.argv[1]
src={'base':'726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63','candidate':'75dc6a2240a608556b527d9fc4fec6ce69036890'}
hist='1756e09dbb55aa1af71165dbf1ad9f0662a22722'
def sha(b): return hashlib.sha256(b).hexdigest()
def git(*args): return subprocess.check_output(['git','-C',repo,*args])
def blob(d): return hashlib.sha1(b'blob '+str(len(d)).encode()+b'\0'+d).hexdigest()
def files(path): return {str(f.relative_to(path)):sha(f.read_bytes()) for f in sorted(path.rglob('*')) if f.is_file()}
production={}; observer={}; tools={}
for arm,rev in src.items():
    arm_dir=run/arm; ids={}
    for entry in git('ls-tree','-r','-z',rev,'--','src','crates','Cargo.toml','Cargo.lock','rust-toolchain.toml','README.md').rstrip(b'\0').split(b'\0'):
        head,path=entry.decode().split('\t',1); expected=head.split()[2]
        assert blob((arm_dir/path).read_bytes())==expected,(arm,path)
        ids[path]=expected
    production[arm]=ids; observer[arm]=files(arm_dir/'bench')
assert observer['base']==observer['candidate']
diff=[f for f in production['base'] if production['base'][f]!=production['candidate'][f]]
assert diff==['src/store.rs'] and set(production['base'])==set(production['candidate'])
assert sha((run/'candidate/src/store.rs').read_bytes())=='868236dac55724b96eedcf96c30e5993d068067ecf4868fa5424fb69b3336f2a'
for f in ('native_panel.py','observer-sha256.txt','observer.patch.gz'):
    content=(run/'tools'/f).read_bytes()
    assert blob(content)==git('rev-parse',f'{hist}:research/engine-kevy/{f}').decode().strip()
    tools[f]=sha(content)
out=dict(arms=src,historical_observer=hist,source_diff=diff,per_arm_production_blobs=production,observer_sha256=observer['base'],historical_tools_sha256=tools,candidate_store_sha256=sha((run/'candidate/src/store.rs').read_bytes()),production_lock_sha256=sha((run/'base/Cargo.lock').read_bytes()))
print(json.dumps(out,indent=2))
