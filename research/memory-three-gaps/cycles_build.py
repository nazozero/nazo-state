import os,shutil,sys,subprocess
from pathlib import Path
p=Path(sys.argv[1]).resolve();wd=p/"ref/research/memory-isolation"
shutil.copyfile(p/"cycle.rs",wd/"cycle.rs")
m=wd/"Cargo.toml";orig=m.read_text()
try:
 m.write_text(orig+'\n[[bin]]\nname="cycle"\npath="cycle.rs"\n')
 subprocess.run(["cargo","build","--release","--offline","--locked","--bin","cycle"],cwd=wd,env=dict(os.environ,CARGO_TARGET_DIR=str(p/"target")),check=True)
 shutil.copy2(p/"target/release/cycle",p/"cycle")
finally:m.write_text(orig)
