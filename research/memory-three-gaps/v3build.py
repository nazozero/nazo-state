import os,sys,shutil,subprocess
from pathlib import Path
p=Path(sys.argv[1]).resolve()
for b in ("stock","owned","word"):
    env=dict(os.environ,CARGO_TARGET_DIR=str(p/("full-v3-id-"+b)),RUSTFLAGS="-C target-cpu=x86-64-v3")
    subprocess.run(["cargo","build","--release","--locked","--offline","--bin","panel"],cwd=p/("panel-"+b),env=env,check=True)
    shutil.copy2(Path(env["CARGO_TARGET_DIR"])/"release/panel",p/("v3-"+b))

import hashlib
assert len({hashlib.sha256((p/('v3-'+b)).read_bytes()).digest() for b in ('stock','owned','word')})==3
