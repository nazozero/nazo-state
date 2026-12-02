#!/usr/bin/env python3
"""Small host receipts, plus optional old/new public-API WAL reopen control."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

p=argparse.ArgumentParser();p.add_argument('--compatibility', action='store_true');a=p.parse_args()
out=Path('/root/gather-measure')
def command(args,cwd=None):
    return subprocess.check_output(args,cwd=cwd,text=True).strip()
def read(path):
    p=Path(path);return p.read_text() if p.exists() else None
receipt={'uname':list(os.uname()),'affinity':sorted(os.sched_getaffinity(0)),
    'rustc':command(['rustc','+1.100.0','-vV']),
    'filesystem':command(['findmnt','-n','-o','SOURCE,FSTYPE,OPTIONS','-T','/tmp']),
    'cpu.max':read('/sys/fs/cgroup/cpu.max'),'cpu.stat':read('/sys/fs/cgroup/cpu.stat'),
    'cpu.cfs_quota_us':read('/sys/fs/cgroup/cpu/cpu.cfs_quota_us'),
    'cpu.cfs_period_us':read('/sys/fs/cgroup/cpu/cpu.cfs_period_us'),
    'pressure':read('/proc/pressure/cpu'),
    'elf':{name:hashlib.sha256((out/name).read_bytes()).hexdigest() for name in ['baseline','candidate']},
    'source_main':command(['git','rev-parse','HEAD'], '/root/phase2-93'),
    'cargo_lock_sha256':hashlib.sha256(Path('/root/phase2-93/Cargo.lock').read_bytes()).hexdigest()}
if a.compatibility:
    def binary(repo):
        text=command(['cargo','+1.100.0','test','--features','persistence','--locked','--test',
            'write_contract','--no-run','--message-format=json'],repo)
        return next(o['executable'] for line in text.splitlines() if (o:=json.loads(line)).get('executable'))
    binaries={'baseline':binary('/root/phase2-93'),'candidate':binary('/root/gather-22001')}
    receipt['compatibility']=[]
    for writer,reader in [('baseline','candidate'),('candidate','baseline')]:
        with tempfile.TemporaryDirectory(prefix='gather-compat-') as tmp:
            for name,phase in [(writer,'short-ok'),(reader,'reopen')]:
                env=dict(os.environ,NAZO_WRITE_DIR=tmp,NAZO_WRITE_PHASE=phase,NAZO_WRITE_EXPECT='2')
                subprocess.run([binaries[name],'--exact','write_fault_worker','--ignored','--nocapture'],
                    env=env,check=True,capture_output=True)
        receipt['compatibility'].append({'writer':writer,'reader':reader,'passed':True,
            'test_elf_sha256':{k:hashlib.sha256(Path(v).read_bytes()).hexdigest() for k,v in binaries.items()}})
    receipt['candidate_source_sha256']=hashlib.sha256(Path('/root/gather-22001/src/journal.rs').read_bytes()).hexdigest()
(out/'environment.json').write_text(json.dumps(receipt,indent=2)+'\n')
print('identity and compatibility complete',flush=True)
