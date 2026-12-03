import shutil,sys,subprocess,os
from pathlib import Path
p=Path(sys.argv[1]).resolve();wd=p/"ref/research/memory-isolation"
for f in ("typed.rs","hash_checks.rs"):shutil.copyfile(p/f,wd/f)
m=wd/"Cargo.toml";orig=m.read_text()
try:
 m.write_text(orig+'\n[[bin]]\nname="hashchecks"\npath="hash_checks.rs"\n')
 subprocess.run(["cargo","run","--offline","--release","--locked","--bin","hashchecks"],cwd=wd,env=dict(os.environ,CARGO_TARGET_DIR=str(p/"target")),check=True)
finally:m.write_text(orig)
