import os,sys,shutil,subprocess,hashlib
from pathlib import Path
p=Path(sys.argv[1]).resolve()
src=p/"ref"
tree=p/"always-core";tree.mkdir()
for n in ("src","crates"):shutil.copytree(src/n,tree/n)
for n in ("Cargo.toml","Cargo.lock","README.md","rust-toolchain.toml"):shutil.copyfile(src/n,tree/n)
store=tree/"src/store.rs";s=store.read_text()
a="    #[inline]\n    pub fn prepare_read<'a, Q>"
assert s.count(a)==1;store.write_text(s.replace(a,a.replace("#[inline]","#[inline(always)]")))
for arm,base,always,outline in (("inline-stock","stock",True,False),("inline-typed","typed",True,False),("outline-typed","typed",False,True)):
 work=p/("code-"+arm);work.mkdir()
 for n in ("Cargo.toml","Cargo.lock","panel.rs","export.rs","recovery.rs"):shutil.copyfile(p/("panel-"+base)/n,work/n)
 if always:
    m=work/"Cargo.toml";v=m.read_text();assert "../ref" in v;m.write_text(v.replace("../ref","../always-core"))
 if outline:
    f=work/"panel.rs";v=f.read_text();a="#[inline(always)]\n    fn hash_one<T:Hash>";assert v.count(a)==1
    f.write_text(v.replace(a,a.replace("always","never")))
 env=dict(os.environ,CARGO_TARGET_DIR=str(p/("build-"+arm)))
 subprocess.run(["cargo","build","--offline","--release","--locked","--bin","panel"],cwd=work,env=env,check=True)
 shutil.copy2(Path(env["CARGO_TARGET_DIR"])/"release/panel",p/arm)
