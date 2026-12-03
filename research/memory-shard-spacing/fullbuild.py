import os, shutil, subprocess, sys
from pathlib import Path
root=Path(sys.argv[1]).resolve()
harness=Path(sys.argv[2]).resolve()
for arm in ("base","split"):
    panel=root/(arm+"-panel-src")
    panel.mkdir(exist_ok=False)
    for f in ("Cargo.toml","Cargo.lock","panel.rs","recovery.rs","export.rs"):
        shutil.copyfile(harness/f,panel/f)
    manifest=panel/"Cargo.toml"
    manifest.write_text(manifest.read_text().replace("../prod","../"+arm))
    subprocess.run(["cargo","build","--locked","--offline","--release","--bin","panel"],cwd=panel,
        env=dict(os.environ,CARGO_TARGET_DIR=str(root/"full-target")),check=True)
    shutil.copy2(root/"full-target/release/panel",root/(arm+"-panel"))
