"""Build the fixed direct Memory driver from the given production checkout, three times."""
from pathlib import Path
import os, shutil, subprocess, sys, tarfile
root=Path(sys.argv[1]).resolve()
archive=Path(sys.argv[2]).resolve()
fixture=Path(sys.argv[3]).resolve()
for arm in ("base","compact","split"):
    tree=root/arm
    tree.mkdir(exist_ok=False)
    with tarfile.open(archive) as tar:
        tar.extractall(tree, filter="data")
    dst=tree/"research/memory-isolation"
    dst.mkdir(parents=True,exist_ok=True)
    for name in ("Cargo.toml","Cargo.lock","panel.rs","coexist.rs"):
        shutil.copyfile(fixture/name,dst/name)
    store=tree/"src/store.rs"
    s=store.read_text()
    if arm=="compact":
        assert s.count("#[repr(align(128))]")==1
        s=s.replace("#[repr(align(128))]","#[repr(align(64))]")
    if arm=="split":
        a="pub(crate) struct Table<K, V> {"
        b="RwLock::new(Table {"
        assert s.count(a)==s.count(b)==1
        s=s.replace(a,"#[repr(C)]\n"+a+"\n    _spacing: [u8; 56],").replace(b,b+"\n                            _spacing: [0; 56],")
    store.write_text(s)
    env=dict(os.environ,CARGO_TARGET_DIR=str(root/"target"))
    subprocess.run(["cargo","build","--locked","--offline","--release","--bin","memory-isolation"],cwd=dst,env=env,check=True)
    shutil.copy2(root/"target/release/memory-isolation",root/(arm+".elf"))
    # Test-only type introspection; appended after each measured ELF was copied.
    # The before/after file below is not part of any measured build.
    p=store.read_text()
    store.write_text(p+'''
#[cfg(test)]
mod memory_geometry_probe {
    use super::*;
    #[test]
    fn offsets() {
        let store = Store::<[u8;16],Vec<u8>>::with_shards(0,8);
        let shard = &store.shards[0];
        let base = std::ptr::from_ref(shard).addr();
        let lock = std::ptr::from_ref(&shard.0).addr();
        let guard = shard.0.read();
        let tab = std::ptr::from_ref(&guard.entries).addr();
        println!("SHARD={} LOCK={} ENTRIES={} SUMMARY={}",std::mem::size_of_val(shard),lock-base,tab-base,std::ptr::from_ref(&shard.1).addr()-base);
    }
}
''')
    try:
        proc=subprocess.run(["cargo","test","--locked","--offline","-p","nazo-state","--lib","memory_geometry_probe","--","--nocapture"],cwd=tree,env=env,capture_output=True,text=True,check=True)
        print(arm,next(l for l in proc.stdout.splitlines() if "SHARD=" in l),flush=True)
    finally:
        store.write_text(p)
