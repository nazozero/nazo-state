from pathlib import Path
import os,sys,subprocess,shutil
root=Path(sys.argv[1]).resolve()
p=root/"base/research/memory-isolation"
shutil.copyfile(root/"slots.rs",p/"slots.rs")
manifest=p/"Cargo.toml"
original=manifest.read_text()
try:
    manifest.write_text(original+'\n[[bin]]\nname="slots"\npath="slots.rs"\n')
    subprocess.run(["cargo","build","--offline","--release","--locked","--bin","slots"],cwd=p,env=dict(os.environ,CARGO_TARGET_DIR=str(root/"target")),check=True)
    shutil.copy2(root/"target/release/slots",root/"slots")
finally:
    manifest.write_text(original)
