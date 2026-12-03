"""Inputs: prod git archive, candidate git archive, evidence check-out, V length-control replay."""
import hashlib,json,tarfile,sys
from pathlib import Path
def h(b):return hashlib.sha256(b).hexdigest()
def tree(p):
    with tarfile.open(p) as f:return {m.name.removeprefix('./'):f.extractfile(m).read() for m in f if m.isfile()}
b,c=map(tree,sys.argv[1:3]);d=Path(sys.argv[3]);r=Path(sys.argv[4])
for label,t in [('main',b),('candidate',c)]:
    manifest='docs/convergence/source-manifest.json';files=json.loads(t[manifest])['files']
    assert set(files)==set(t)-{manifest}
    assert all(h(t[k])==v['sha256'] and len(t[k])==v['bytes'] for k,v in files.items())
    print(label,len(files),'manifest verified',h(t[manifest]))
print('git changes',sorted(k for k in b.keys()|c.keys() if b.get(k)!=c.get(k)))
for p in ('Cargo.toml','Cargo.lock','rust-toolchain.toml','crates/nazo-state-server/Cargo.toml','src/store.rs','src/commit.rs','src/clock.rs'):
    assert b[p]==c[p];print('identical',p,h(c[p]))
history=[tree(d/'offline-visit-source.tar.gz'),tree(d/'byte-reopen-source.tar.gz'),c]
for (name,rows),t in [( (s,json.loads((d/'tested-inputs.json').read_text())[s]),t) for s,t in zip(('prior','combined','split'),history)]:
    assert all(h(t[k])==v['archive']==v['builder'] for k,v in rows.items());print('author input receipt vs source tree',name,len(rows))
elf=dict((p,i) for i,p in (s.split() for s in (d/'ELF.sha256').read_text().splitlines()))
with tarfile.open(d/'measured-elf.tar.xz') as t:
    for k,digest in elf.items():assert h(t.extractfile(k).read())==digest
for host in ('0js','78t','bad'):
    assert set(json.loads((d/host/'env.json').read_text())['binaries'].values())=={elf['baseline/probe'],elf['split/probe']}
    assert set(json.loads((d/'combined'/host/'identity.json').read_text())['binaries'].values())=={elf[k] for k in ('offline/probe','offline/helper','combined/probe','combined/helper')}
old=[json.loads(l) for l in (d/'lengths.jsonl').read_text().splitlines()]
new=[json.loads(l) for l in r.read_text().splitlines()]
assert len(old)==len(new)==10
for x,y in zip(old,new):
    assert {k:v for k,v in x.items() if k!='arm'}=={k:v for k,v in y.items() if k!='arm'}
print('10 author length-control outcomes reproduced in original order; all 9 ELF digests and all host receipt associations verified')

