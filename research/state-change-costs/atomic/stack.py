"""Compare supported fixed-size Codec outputs on explicitly identical Rust worker stacks."""
import hashlib
import itertools
import json
import os
import resource
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

repo=Path(subprocess.check_output(['git','rev-parse','--show-toplevel'],text=True).strip())
base=sys.argv[1]
out=Path(sys.argv[2]).resolve()
out.mkdir(parents=True,exist_ok=True)
patch=Path(sys.argv[3]).resolve() if len(sys.argv)>3 else Path(__file__).resolve().parent/'typed.patch'
resource.setrlimit(resource.RLIMIT_CORE,(0,0))
source=r'''
use nazo_state::{ByteStore, Change, Codec, OwnedBytes, TypedStore, WriteStore};
use std::{io, sync::Arc};

struct Sample<const N:usize>(u8);
impl<const N:usize> Codec for Sample<N> {
    type Encoded<'a> = [u8;N];
    type View<'a> = u8;
    fn encode(&self) -> io::Result<[u8;N]> { Ok([self.0;N]) }
    fn into_encoded(self) -> io::Result<impl OwnedBytes> { Ok([self.0;N]) }
    fn decode(v:&[u8]) -> io::Result<u8> {
        if v.len()!=N { return Err(io::ErrorKind::InvalidData.into()); }
        Ok(v[0])
    }
}
macro_rules! overwrite {
    ($typed:expr,$op:expr) => {{
        if $op=="set" {
            $typed.set_owned(b"record",Sample::<N>(83))?;
        } else {
            $typed.update(b"record", |old| {
                assert_eq!(old.unwrap().value,41);
                Ok((Change::set(Sample::<N>(83)),()))
            })?;
        }
    }};
}
fn verify(v:Option<&[u8]>,n:usize) -> bool {
    v.is_some_and(|v| v.len()==n && v.iter().all(|&b|b==83))
}
// Seed raw bytes without placing a large application array in the probe's frame.
#[inline(never)]
fn probe<const N:usize>(mode:&str,op:&str,path:&str) -> io::Result<()> {
    let seed=vec![41u8;N];
    if mode=="memory" {
        let db=Arc::new(ByteStore::new(2));
        db.set(b"record",&seed);
        let typed=TypedStore::<[u8],Sample<N>>::from_bytes(db.clone());
        overwrite!(typed,op);
        assert!(db.read(b"record",|v|verify(v,N)));
    } else {
        let db=Arc::new(WriteStore::open_with_shards(path,2)?);
        db.put(b"record",&seed,None)?;
        let typed=db.typed::<[u8],Sample<N>>();
        overwrite!(typed,op);
        assert!(db.read(b"record",|v|verify(v,N))?);
        drop(typed); drop(db);
        let db=WriteStore::open_with_shards(path,2)?;
        assert!(db.read(b"record",|v|verify(v,N))?);
    }
    Ok(())
}
fn main()->io::Result<()> {
    let a:Vec<_>=std::env::args().collect();
    let stack:usize=a[1].parse().unwrap();
    std::thread::Builder::new().stack_size(stack).spawn(move || {
        match a[2].as_str() {
            "8"=>probe::<8>(&a[3],&a[4],&a[5]),
            "8192"=>probe::<8192>(&a[3],&a[4],&a[5]),
            "65536"=>probe::<65536>(&a[3],&a[4],&a[5]),
            "262144"=>probe::<262144>(&a[3],&a[4],&a[5]),
            "1048576"=>probe::<1048576>(&a[3],&a[4],&a[5]),
            _=>unreachable!()
        }
    })?.join().unwrap()
}
'''
def run(cmd,**kwargs):
    return subprocess.run(cmd,check=True,**kwargs)
manifest={}
for arm in ('A','B'):
    tree=out/arm/'tree'
    tree.mkdir(parents=True)
    archive=out/arm/'source.tar'
    with archive.open('wb') as f:
        run(['git','archive',base,'src','crates','Cargo.toml','Cargo.lock','README.md','rust-toolchain.toml'],stdout=f,cwd=repo)
    run(['tar','-xf',str(archive),'-C',str(tree)])
    if arm=='B':
        with patch.open() as f:
            run(['patch','-p1'],cwd=tree,stdin=f)
    (tree/'examples').mkdir(exist_ok=True)
    (tree/'examples/stack_codec.rs').write_text(source)
    for profile in ('debug','release'):
        opts=['--release'] if profile=='release' else []
        run(['cargo','build','--locked','--features','persistence','--example','stack_codec',*opts,'--target-dir',str(out/arm/'target')],cwd=tree)
        exe=out/arm/'target'/profile/'examples/stack_codec'
        manifest[arm+'-'+profile]=hashlib.sha256(exe.read_bytes()).hexdigest()
(out/'stack-identity.json').write_text(json.dumps(dict(elves=manifest,base=base,patch_sha256=hashlib.sha256(patch.read_bytes()).hexdigest()),indent=2)+'\n')
rows=[]
summary=[]
budgets=[524288,1048576,2097152,4194304,8388608,16777216,33554432,67108864,134217728]
with (out/'stack-raw.jsonl').open('w',buffering=1) as log:
    for profile, mode, op, width in itertools.product(('debug','release'),('memory','write'),('set','update'),(8,8192,65536,262144,1048576)):
        first={}
        for arm in ('A','B'):
            exe=out/arm/'target'/profile/'examples/stack_codec'
            for budget in budgets:
                with tempfile.TemporaryDirectory(dir=out) as path:
                    ret=subprocess.run([str(exe),str(budget),str(width),mode,op,path],capture_output=True,text=True,timeout=30)
                status='ok' if ret.returncode==0 else 'stack-overflow' if 'stack overflow' in ret.stderr.lower() or 'overflowed its stack' in ret.stderr.lower() else 'other-failure'
                row=dict(arm=arm,profile=profile,mode=mode,operation=op,width_bytes=width,stack_bytes=budget,
                         status=status,returncode=ret.returncode,stderr=ret.stderr[-1200:])
                print(json.dumps(row),file=log)
                rows.append(row)
                if status=='other-failure':
                    raise RuntimeError(row)
                if status=='ok':
                    first[arm]=budget
                    break
        case=dict(profile=profile,mode=mode,operation=op,width_bytes=width,first_successful_stack=first)
        summary.append(case)
        if first.get('A')!=first.get('B'):
            print('STACK DIFFERENCE', json.dumps(case),flush=True)
(out/'stack-summary.json').write_text(json.dumps(summary,indent=2)+'\n')
print('STACK ROWS',len(rows),'DIFFERENT CASES',sum(t['first_successful_stack'].get('A')!=t['first_successful_stack'].get('B') for t in summary))
