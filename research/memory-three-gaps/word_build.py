from pathlib import Path
import os,shutil,sys,subprocess
p=Path(sys.argv[1]).resolve()
src=(p/"owned.rs").read_text()
a="fn write(&mut self,bytes:&[u8]) { self.ready().write(bytes); }"
b="""fn write(&mut self,bytes:&[u8]) {
        let h=self.ready();
        let (words, tail)=bytes.as_chunks::<8>();
        for word in words { h.write_u64(u64::from_ne_bytes(*word)); }
        h.write(tail);
    }"""
assert src.count(a)==1
src=src.replace(a,b)
# Check actual std implementation on this toolchain; no bit-equivalence assertion for other targets.
test="""
fn main(){
 for size in [0usize,1,4,16,24,32] {
   let state=RandomState::new();
   let mut pre=state.build_hasher();pre.write_usize(size);
   let f=LengthSeed{normal:state.clone(),width:size,after_prefix:pre};
   for n in 0..260 {
     let v:Vec<_>=(0..n).map(|i|(i*31+n) as u8).collect();
     assert_eq!(state.hash_one(&v),f.hash_one(&v));
     assert_eq!(state.hash_one(std::str::from_utf8(&v).ok()),f.hash_one(std::str::from_utf8(&v).ok()));
     for prefix_len in 0..17 {
       let mut normal=state.build_hasher();let mut fast=f.build_hasher();
       normal.write(&v[..prefix_len.min(n)]);fast.write(&v[..prefix_len.min(n)]);
       normal.write(&v);fast.write(&v);normal.write_i16(-72);fast.write_i16(-72);
       assert_eq!(normal.finish(),fast.finish());
     }
   }
 }
 println!("PASS mixed slice lengths and stream offsets");
}
"""
(p/"word_check.rs").write_text(src+test)
subprocess.run(["rustc","--edition","2024","-O",p/"word_check.rs","-o",p/"word-check"],check=True)
subprocess.run([p/"word-check"],check=True)
for arm in ("owned","word"):
 wd=p/("panel-"+arm)
 if arm=="word":
    wd.mkdir(exist_ok=False)
    for n in ("Cargo.toml","Cargo.lock","panel.rs","recovery.rs","export.rs"):
        shutil.copyfile(p/"panel-owned"/n,wd/n)
    f=wd/"panel.rs";s=f.read_text();assert s.count(a)==1;f.write_text(s.replace(a,b))
    env=dict(os.environ,CARGO_TARGET_DIR=str(p/"fulltarget"))
    subprocess.run(["cargo","build","--locked","--offline","--release","--bin","panel"],cwd=wd,env=env,check=True)
    shutil.copy2(p/"fulltarget/release/panel",p/"hold-word")
