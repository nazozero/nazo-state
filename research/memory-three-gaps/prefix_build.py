from pathlib import Path
import sys,subprocess,os,shutil
root=Path(sys.argv[1]).resolve()
wd=root/"ref/research/memory-isolation"
s=(wd/"hash.rs").read_text().replace("fn primed() -> Primed {",(root/"prefix.rs").read_text()+"\nfn primed() -> Primed {")
s=s.replace('"primed" => run', '"prefix" => run::<V,_,TAKE>(Store::with_hasher_and_shards(0,shards,prefix_build()),seed,cpus),\n        "primed" => run')
(wd/"prefix-control.rs").write_text(s)
m=wd/"Cargo.toml";orig=m.read_text()
try:
    m.write_text(orig+'\n[[bin]]\nname="prefix-control"\npath="prefix-control.rs"\n')
    subprocess.run(["cargo","build","--release","--locked","--offline","--bin","prefix-control"],cwd=wd,env=dict(os.environ,CARGO_TARGET_DIR=str(root/"target")),check=True)
    shutil.copy2(root/"target/release/prefix-control",root/"prefix-control")
finally:m.write_text(orig)
