"""Compile a standalone harness with the optimized rlib from each Cargo release build."""
import subprocess
from pathlib import Path

def build(source, executable, release, baseline):
    if release.is_file():
        rlib=release
        root=next(p for p in release.parents if p.name=='release')
    else:
        root=release
        [rlib]=root.rglob('libnazo_state-*.rlib')
    deps=[arg for d in sorted({p.parent for ext in ('*.rlib','*.so') for p in root.rglob(ext)}) for arg in ['-L','dependency='+str(d)]]
    cfg=['--cfg','baseline'] if baseline else []
    subprocess.run(['rustc','--edition=2024','-C','opt-level=3','-C','codegen-units=1',*cfg,source,'--extern','nazo_state='+str(rlib),*deps,'-o',executable],check=True)
