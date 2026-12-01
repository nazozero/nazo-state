from pathlib import Path
import hashlib,json,subprocess,os,sys,tarfile
D=Path(__file__).resolve().parent
site=int(sys.argv[1])
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
def data(n,count):
    p=D/f'{n}.jsonl'
    a=[json.loads(l) for l in p.read_text().splitlines()]
    assert len(a)==count,(n,len(a),count)
    return a
p=D/'src'
p2=p/'research/74-physical-cost'
new=D/'target/release'
assert subprocess.check_output(['git','-C',str(p),'rev-parse','HEAD'],text=True).strip()=='af3f425c13d345e168eddb91dec60ee53baee237'
assert not subprocess.check_output(['git','-C',str(p),'diff','--name-only','HEAD','--','src','tests','Cargo.toml','Cargo.lock','acceptance'],text=True).strip()
panels={n:data(n,num) for n,num in (('device',84 if site==1 else 42),('extents',48 if site==1 else 24),
  ('smoke',5),('paired',30 if site==1 else 33),('tails',5 if site==1 else 2),('mature',6),('crash',16))}
if site==2:panels|={'probe':data('probe',6),'cold':data('cold',6)}
assert '13 passed; 0 failed' in (D/'logs'/'formal-v2').read_text()
elf=sha(new/'bench74')
for n in ('smoke','paired','tails'):
    for r in panels[n]:
        id=f'{n}-{r["engine"]}-{r["rep"]}-{r["threads"]}-{r["value_bytes"]}'
        raw=D/'raw-v2'/id/'run.json'
        assert r['elf']==elf and r['raw_sha256']==sha(raw)
        assert r['errors']==0 and r['reopen']['verified_keys']==r['keys']
        assert r['deletion']['phases']['verified_absent']==r['keys']
        assert r['verified_keys']==r['keys']
        for k in ('write','read','read_plain'):
            x=json.loads(raw.read_text())[k]
            a=r[k]['hist'];assert a['samples']==sum(s for _,s in x['hist']['bins'])
            assert all(a[f]==x['hist'][f] for f in a)
        if n=='tails':assert r['write']['hist']['samples']==100000 and r['write']['hist']['p999_ns']
refs={}
for x in ('redis','valkey'):
    source=Path('/workspace/nazo-interface-study-20261201')/'references'/f'{x}-source'/'src'/f'{x}-server'
    refs[x]={'elf':sha(source),'version':subprocess.check_output([str(source),'--version'],text=True).strip()}
assert refs['redis']['elf']=='d0d2a285d5cf5b3b829cf2dad9068c74585e3c10faa5635a27fd0606680dd633'
assert refs['valkey']['elf']=='27bac30ceaa305d35eddd590682e170bdd292045a26ce23b9673b59a63ec8944'
rustroot=Path('/workspace/nazo-persist-causal-20261201') if site==1 else Path('/workspace/nazo-interface-study-20261201')
kevy=next((rustroot/'.cargo/registry/cache').glob('*/kevy-embedded-7.0.0.crate'))
assert sha(kevy)==json.loads((p/'acceptance/versions.json').read_text())['kevy']['crate_sha256']
s={'site':site,'core':subprocess.check_output(['git','-C',str(p),'rev-parse','HEAD^{tree}'],text=True).strip(),
   'bench':elf,'fault':sha(new/'fault74'),'fault_hook':sha(D/'fault.so'),
   'lmdb':sha(Path('/lib/x86_64-linux-gnu/liblmdb.so.0')),'sqlite':sha(Path('/lib/x86_64-linux-gnu/libsqlite3.so.0')),
   'kevy_crate':sha(kevy),'refs':refs,
   'rust':subprocess.check_output([str(rustroot/'.rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc'),'-vV'],text=True),
   'build_inputs':{str(f.relative_to(p2)):sha(f) for f in p2.rglob('*') if f.is_file()},
   'device':json.loads((D/'device-identity.json').read_text()),'extents':json.loads((D/'extents-identity.json').read_text()),
   'rows':{k:len(a) for k,a in panels.items()},'qualification':'#73 guest; no host isolation or physical power-loss claim'}
(D/'seal.json').write_text(json.dumps(s,indent=2)+'\n')
with tarfile.open(D/f'site{site}.tgz','w:gz',compresslevel=4) as tar:
    for n in tuple(f'{p}.jsonl' for p in panels)+('seal.json','device-identity.json','extents-identity.json'):
        tar.add(D/n,arcname=n)
print('SEALED',site,s['rows'])

