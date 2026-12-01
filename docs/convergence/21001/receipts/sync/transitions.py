"""Verify one real fdatasync per acknowledged two-key batch outside measurement."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary',type=Path);p.add_argument('data_root',type=Path);p.add_argument('receipt',type=Path)
    a=p.parse_args()
    code=Path(__file__).with_name('count_sync.c')
    with tempfile.TemporaryDirectory() as tmp,tempfile.TemporaryDirectory(dir=a.data_root) as data:
        shim=Path(tmp)/'count.so'
        subprocess.run(['cc','-O2','-Wall','-Wextra','-Werror','-shared','-fPIC',code,'-o',shim],check=True)
        root=Path(data);seed=root/'seed';seed.mkdir()
        cases=[]
        with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            subprocess.run([a.binary,seed,'32','seed','static'],check=True)
            for workload in ['replace','remove']:
                for mode in ['static','dynamic']:
                    state=root/(workload+'-'+mode);shutil.copytree(seed,state)
                    trace=Path(tmp)/(workload+'-'+mode+'.txt')
                    env=dict(os.environ,LD_PRELOAD=str(shim),F21001_COUNT_WAL=str(state/'state.wal'),F21001_COUNT_OUTPUT=str(trace))
                    r=subprocess.run([a.binary,state,'32',workload,mode],env=env,check=True,capture_output=True,text=True)
                    assert r.stdout.splitlines()[-1].startswith('RESULT ') and not r.stderr
                    stamps=trace.read_text().splitlines()
                    assert stamps==['1']*32
                    cases.append(dict(workload=workload,api=mode,acknowledged_batches=32,successful_wal_fdatasync=len(stamps)))
        a.receipt.write_text(json.dumps(dict(elf_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),cases=cases),indent=2)+'\n')
if __name__=='__main__':
    main()
