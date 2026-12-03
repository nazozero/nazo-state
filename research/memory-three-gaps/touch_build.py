import sys,os,subprocess,shutil
from pathlib import Path
p=Path(sys.argv[1]).resolve();wd=p/"ref/research/memory-isolation"
s=(wd/"panel.rs").read_text()
s=s.replace("fn main() {",(p/"touch.rs").read_text()+"\nfn main() {")
a='"read" => dispatch::<Vec<u8>,false>(&args[1],shards,seed,&cpus),'
assert s.count(a)==1
s=s.replace(a,"\n".join(f'"d{d}" => dispatch::<Depth<{d}>,false>(&args[1],shards,seed,&cpus),' for d in (0,1,2)))
(wd/"touch.rs").write_text(s);m=wd/"Cargo.toml";orig=m.read_text()
try:
 m.write_text(orig+'\n[[bin]]\nname="touch"\npath="touch.rs"\n')
 subprocess.run(["cargo","build","--release","--offline","--locked","--bin","touch"],cwd=wd,env=dict(os.environ,CARGO_TARGET_DIR=str(p/"target")),check=True)
 shutil.copy2(p/"target/release/touch",p/"touch")
finally:m.write_text(orig)
