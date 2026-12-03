import os,sys,shutil,subprocess
from pathlib import Path
p=Path(sys.argv[1]).resolve()
s=(p/"owned.rs").read_text()
s=s.replace("struct LengthSeed {","struct LengthSeed<K> {").replace("impl LengthSeed {","impl<K> LengthSeed<K> {").replace("fn new<K>(", "fn new(")
s=s.replace("width: usize,","key_type: std::marker::PhantomData<fn()->K>,").replace("Self{normal,width,after_prefix}","Self{normal,key_type:std::marker::PhantomData,after_prefix}")
s=s.replace("struct Query {","struct Query<K> {").replace("impl Query {","impl<K> Query<K> {").replace("impl Hasher for Query {","impl<K> Hasher for Query<K> {")
s=s.replace("n==self.width","n==std::mem::size_of::<K>()").replace("impl BuildHasher for LengthSeed","impl<K> BuildHasher for LengthSeed<K>").replace("type Hasher=Query;","type Hasher=Query<K>;").replace("fn build_hasher(&self)->Query {","fn build_hasher(&self)->Query<K> {").replace("width:self.width","key_type:std::marker::PhantomData")
(p/"typed.rs").write_text(s)
wd=p/"panel-typed";wd.mkdir(exist_ok=False)
for name in ("Cargo.toml","Cargo.lock","panel.rs","recovery.rs","export.rs"):
    shutil.copyfile(p/"panel-owned"/name,wd/name)
panel=wd/"panel.rs"
v=panel.read_text().replace((p/"owned.rs").read_text(),s).replace("T, LengthSeed>","T, LengthSeed<Key>>").replace("LengthSeed::new::<Key>","LengthSeed::<Key>::new")
assert v!=panel.read_text();panel.write_text(v)
env=dict(os.environ,CARGO_TARGET_DIR=str(p/"typed-target"))
subprocess.run(["cargo","build","--offline","--locked","--release","--bin","panel"],cwd=wd,env=env,check=True)
shutil.copy2(p/"typed-target/release/panel",p/"typed")
