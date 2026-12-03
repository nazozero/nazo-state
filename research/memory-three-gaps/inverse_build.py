from pathlib import Path
import os,sys,subprocess,shutil
p=Path(sys.argv[1]).resolve()
s=(p/"allocation_probe.rs").read_text()
s=s.replace('c"libtc.so"', 'c"libc.so.6"').replace("|libc::RTLD_DEEPBIND","").replace('c"tc_malloc"','c"malloc"').replace('c"tc_memalign"','c"memalign"').replace('c"tc_free"','c"free"')
s=s.replace("l.size()>1032","l.size()<=1032")
s=s[s.index("use std::alloc"):]
(p/"inverse.rs").write_text("// Linux isolated probe: preloaded global allocator for small Rust layouts, public glibc symbols for large layouts.\n"+s)
for name in ("stock","typed","cycles"):
 wd=p/("panel-"+name) if name!="cycles" else p/"ref/research/memory-isolation"
 m=wd/"Cargo.toml";orig=m.read_text()
 f=wd/("cycle.rs" if name=="cycles" else "panel.rs");code=f.read_text()
 try:
    if name=="cycles":m.write_text(orig+'\n[[bin]]\nname="cycle"\npath="cycle.rs"\n')
    f.write_text("mod inverse;\n"+code);shutil.copyfile(p/"inverse.rs",wd/"inverse.rs")
    env=dict(os.environ,CARGO_TARGET_DIR=str(p/("inverse-target-"+name)))
    b="cycle" if name=="cycles" else "panel"
    subprocess.run(["cargo","build","--offline","--locked","--release","--bin",b],cwd=wd,env=env,check=True)
    shutil.copy2(Path(env["CARGO_TARGET_DIR"])/"release"/b,p/("inv-"+name))
 finally:f.write_text(code);m.write_text(orig)
