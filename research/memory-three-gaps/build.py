from pathlib import Path
import sys, shutil, os, subprocess
from itertools import product
root=Path(sys.argv[1]).resolve()
old=Path("/tmp/nazo-memory-cost-03")
def compile(tree,wd,name,flags=None):
    env=dict(os.environ,CARGO_TARGET_DIR=str(root/("v3target" if flags else "target")))
    if flags:env["RUSTFLAGS"]=flags
    subprocess.run(["cargo","build","--locked","--offline","--release","--bin",name],cwd=wd,env=env,check=True)
    return Path(env["CARGO_TARGET_DIR"])/"release"/name
ref=old/"split"
for a in ("ref","hot","value","v3"):
    tree=root/a
    tree.mkdir()
    for src in ("src","crates"):
        shutil.copytree(ref/src,tree/src)
    for src in ("Cargo.toml","Cargo.lock","README.md","rust-toolchain.toml"):
        shutil.copyfile(ref/src,tree/src)
    wd=tree/"research/memory-isolation"
    wd.mkdir(parents=True)
    for src in ("Cargo.toml","Cargo.lock","panel.rs","coexist.rs"):
        shutil.copyfile(ref/"research/memory-isolation"/src,wd/src)
    store=tree/"src/store.rs"
    s=store.read_text()
    before="""pub(crate) struct Record<K, V> {
    pub(crate) hash: u64,
    pub(crate) key: K,
    pub(crate) value: V,
    pub(crate) expires_at: Option<Instant>,
}"""
    if a in ("hot","value"):
        fields=["key: K","value: V","expires_at: Option<Instant>","hash: u64"] if a=="hot" else ["value: V","expires_at: Option<Instant>","key: K","hash: u64"]
        after="#[repr(C)]\npub(crate) struct Record<K, V> {\n"+"".join("    pub(crate) "+v+",\n" for v in fields)+"}"
        assert s.count(before)==1
        store.write_text(s.replace(before,after))
    exe=compile(tree,wd,"memory-isolation","-C target-cpu=x86-64-v3" if a=="v3" else None)
    shutil.copy2(exe,root/(a+".elf"))
    # Print real geometry after freezing the measured binary.
    previous=store.read_text()
    store.write_text(previous+'''
#[cfg(test)] mod record_probe {
    use super::*;
    fn show<K,V>() {
        use std::mem::{size_of,offset_of};
        println!("GEOMETRY {:?} {:?} slot={} k={} v={} ttl={} h={}",std::any::type_name::<K>(),std::any::type_name::<V>(),size_of::<Record<K,V>>(),offset_of!(Record<K,V>,key),offset_of!(Record<K,V>,value),offset_of!(Record<K,V>,expires_at),offset_of!(Record<K,V>,hash));
    }
    #[test] fn geometry(){show::<[u8;16],Vec<u8>>();show::<u8,u8>();show::<u64,u64>();show::<Vec<u8>,Vec<u8>>();show::<u8,u128>();show::<[u8;17],u128>();}
}
''')
    try:
        out=subprocess.check_output(["cargo","test","--locked","--offline","--lib","record_probe","--","--nocapture"],cwd=tree,env=dict(os.environ,CARGO_TARGET_DIR=str(root/"tests")),text=True)
        for line in out.splitlines():
            if "GEOMETRY " in line:print(a,line,flush=True)
    finally:store.write_text(previous)
