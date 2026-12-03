"""Usage: python3 run.py /path/to/nazo-shard-persistence/src/disk.rs"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
source = Path(sys.argv[1]).resolve()
rows = []
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    driver = (here/'main.rs').read_text().replace('"disk.rs"', json.dumps(str(source)))
    (work/'main.rs').write_text(driver)
    subprocess.run(['rustc','--edition=2024','-Awarnings','-O',work/'main.rs','-o',work/'probe'],check=True)
    so = work/'count.so'
    subprocess.run(['cc','-Wall','-Wextra','-Werror','-fPIC','-shared',here/'count.c','-ldl','-o',so],check=True)
    for wal in (True, False):
        for sync in (False, True):
            with tempfile.TemporaryDirectory(dir=work) as test:
                gate = Path(test)/'gate'
                env = dict(os.environ,LD_PRELOAD=str(so),SHARD_SYNC_GATE=str(gate))
                cmd = [work/'probe',str(wal).lower(),str(sync).lower(),Path(test)/'db',gate]
                calls = subprocess.check_output(cmd, env=env,text=True).splitlines()
                expected = ['fsync']*(5 if wal else 4) if sync else []
                if calls != expected:
                    raise RuntimeError((wal,sync,expected,calls))
                rows.append({'mode':'AsyncWalAndSnapshot' if wal else 'SnapshotOnly','sync_generation':sync,'calls':calls})
print(json.dumps(rows,indent=2))
