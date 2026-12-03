import sys,os,shutil,subprocess
from pathlib import Path
p=Path(sys.argv[1]).resolve();wd=p/"ref/research/memory-isolation"
for a in ("allocation_probe","inverse"):
    shutil.copyfile(p/(a+".rs"),wd/(a+".rs"))
    f=wd/"alloc-test.rs";f.write_text("mod "+a+";\n"+(p/"allocator_checks.rs").read_text())
    m=wd/"Cargo.toml";orig=m.read_text()
    try:
        m.write_text(orig+'\n[[bin]]\nname="alloc-test"\npath="alloc-test.rs"\n')
        env=dict(os.environ,CARGO_TARGET_DIR=str(p/"target"))
        subprocess.run(["cargo","build","--offline","--locked","--release","--bin","alloc-test"],cwd=wd,env=env,check=True)
        env["LD_LIBRARY_PATH"]=str(p)
        if a=="inverse":env["LD_PRELOAD"]=str(p/"libtc.so")
        print(a,subprocess.check_output([p/"target/release/alloc-test"],env=env,text=True).strip())
    finally:m.write_text(orig)
