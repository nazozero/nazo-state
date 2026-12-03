#!/usr/bin/env python3
"""Longer timed observation of a local shard's snapshot window."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

here=Path(__file__).resolve().parent
assert "NAZO_BENCH_OS_ONLY" not in os.environ, "scored runs require the explicit sync checkpoint"
disk=Path(sys.argv[1]).resolve()
disk.mkdir(parents=True,exist_ok=True)
out=Path(sys.argv[2]).resolve()
arms=['rotate','snapshot']
def digest(p): return hashlib.sha256(p.read_bytes()).hexdigest()

with tempfile.TemporaryDirectory() as source:
    tmp=Path(source)
    shutil.copytree(here/'src',tmp/'src')
    shutil.copy(here/'Cargo.lock',tmp)
    manifest=(here/'Cargo.toml').read_text()
    for dep in ('../..','../../crates/nazo-shard-persistence'):
        manifest=manifest.replace('path = "'+dep+'"','path = '+json.dumps(str((here/dep).resolve())))
    (tmp/'Cargo.toml').write_text(manifest)
    main=tmp/'src/main.rs'
    s=main.read_text()
    a=s.index('            "rotate" => Self {')
    b=s.index('            "sparse" => Self {',a)
    profile=s[a:b]
    assert profile.count('ops_per_writer: 8192,')==1
    main.write_text(s[:a]+profile.replace('ops_per_writer: 8192,','ops_per_writer: 65_536,')+s[b:])
    subprocess.run(['cargo','build','--locked','--offline','--release','--manifest-path',tmp/'Cargo.toml','--target-dir',tmp/'target'],check=True)
    exe=tmp/'target/release/shard-async-bench'
    identity={'driver':digest(main),'original_driver':digest(here/'src/main.rs'),'adapter':digest(here/'src/candidate.rs'),'elf':digest(exe)}
    with out.open('x') as f:
        for r in range(3):
            order=arms if r%2==0 else arms[::-1]
            for arm in order:
                with tempfile.TemporaryDirectory(dir=disk) as d:
                    seed=814507+37*r
                    p=subprocess.run([exe,arm,'rotate',Path(d)/'db',str(seed),'yes'],text=True,capture_output=True,check=True,timeout=120)
                    m={k:int(v) for k,v in (line.split('\t') for line in p.stdout.splitlines())}
                    assert m['operations']==262144 and m['keys_checked']==m['reopened_keys_checked']==4096
                    f.write(json.dumps({'round':r,'arm':arm,'seed':seed,'order':order.index(arm),'identity':identity,'metrics':m})+'\n')
                    f.flush()
