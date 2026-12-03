from pathlib import Path
import os,sys,shutil,subprocess
p=Path(sys.argv[1]).resolve(); orig=Path("/tmp/nazo-memory-cost-03/split-panel-src")
for arm in ("prefix","owned","stock"):
 dest=p/("panel-"+arm)
 dest.mkdir(exist_ok=False)
 for name in ("Cargo.toml","Cargo.lock","panel.rs","recovery.rs","export.rs"):
    shutil.copyfile(orig/name,dest/name)
 m=dest/"Cargo.toml";m.write_text(m.read_text().replace("../split","../ref"))
 f=dest/"panel.rs";s=f.read_text()
 if arm!="stock":
    if arm=="prefix":
        src="use std::hash::{BuildHasher,DefaultHasher,RandomState,Hash};\n"+(p/"prefix.rs").read_text()
        src=src[:src.index("fn prefix_build")]
        kind="Prefix";build="Prefix::for_key::<Key>(std::hash::RandomState::new())"
    else:
        src=(p/"owned.rs").read_text()
        kind="LengthSeed";build="LengthSeed::new::<Key>(std::hash::RandomState::new())"
    assert s.count("Memory(Store<Key, T>)")==1 and s.count("Store::with_shards(0, c.shards)")==1
    s=s.replace("type Key = [u8; 16];",src+"\ntype Key = [u8; 16];").replace("Memory(Store<Key, T>)","Memory(Store<Key, T, "+kind+">)").replace("Store::with_shards(0, c.shards)","Store::with_hasher_and_shards(0, c.shards, "+build+")")
    f.write_text(s)
 env=dict(os.environ,CARGO_TARGET_DIR=str(p/"fulltarget"))
 subprocess.run(["cargo","build","--offline","--locked","--release","--bin","panel"],cwd=dest,env=env,check=True)
 shutil.copy2(p/"fulltarget/release/panel",p/("hold-"+arm))
