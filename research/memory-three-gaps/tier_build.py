import os,sys,shutil,subprocess
from pathlib import Path
p=Path(sys.argv[1]).resolve()
for name,src,binname in (("stock","panel.rs","panel"),("owned","panel.rs","panel"),("cycles","cycle.rs","cycle")):
 wd=p/("panel-"+name) if name!="cycles" else p/"ref/research/memory-isolation"
 m=wd/"Cargo.toml";orig=m.read_text();f=wd/src;code=f.read_text()
 try:
    if name=="cycles":m.write_text(orig+'\n[[bin]]\nname="cycle"\npath="cycle.rs"\n')
    f.write_text('mod allocation_probe;\n'+code)
    shutil.copyfile(p/"allocation_probe.rs",wd/"allocation_probe.rs")
    env=dict(os.environ,CARGO_TARGET_DIR=str(p/("target" if name=="cycles" else "fulltarget")))
    subprocess.run(["cargo","build","--offline","--locked","--release","--bin",binname],cwd=wd,env=env,check=True)
    shutil.copy2(Path(env["CARGO_TARGET_DIR"])/"release"/binname,p/("tier-"+name))
 finally:f.write_text(code);m.write_text(orig)
