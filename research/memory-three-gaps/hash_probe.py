from pathlib import Path
import os,sys,subprocess,shutil
root=Path(sys.argv[1]).resolve()
wd=root/"ref/research/memory-isolation"
before=(wd/"panel.rs").read_text()
after=before.replace("impl<V: Value> Backend<V> for Store<Key,V> {","impl<V: Value, S: std::hash::BuildHasher+Sync> Backend<V> for Store<Key,V,S> {")
after=after.replace("fn dispatch<V: Value",'''
use std::hash::{BuildHasher,DefaultHasher,Hash,RandomState};
#[derive(Clone)]
struct Primed(DefaultHasher);
impl BuildHasher for Primed {
    type Hasher=DefaultHasher;
    #[inline(always)]
    fn build_hasher(&self)->DefaultHasher { self.0.clone() }
}
fn primed() -> Primed {
    let stock=RandomState::new();
    let fast=Primed(stock.build_hasher());
    fn check<T: Hash>(x:T,a:&RandomState,b:&Primed) {assert_eq!(a.hash_one(&x),b.hash_one(&x));}
    for i in 0..1024 {
        check(key(i),&stock,&fast); check((i,Some(i)),&stock,&fast); check(i.to_string(),&stock,&fast);
        check(&key(i)[..i%17],&stock,&fast);
    }
    fast
}
fn dispatch<V: Value''').replace('"kevy" => run::<V,_,TAKE>','"primed" => run::<V,_,TAKE>(Store::with_hasher_and_shards(0,shards,primed()),seed,cpus),\n        "kevy" => run::<V,_,TAKE>')
assert after!=before
(wd/"hash.rs").write_text(after)
m=wd/"Cargo.toml"; orig=m.read_text();m.write_text(orig+'\n[[bin]]\nname="hash-control"\npath="hash.rs"\n')
try:
    subprocess.run(["cargo","build","--release","--locked","--offline","--bin","hash-control"],cwd=wd,env=dict(os.environ,CARGO_TARGET_DIR=str(root/"target")),check=True)
    shutil.copy2(root/"target/release/hash-control",root/"hash-control")
finally:m.write_text(orig)
