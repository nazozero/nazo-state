#!/usr/bin/env python3
"""Compare the independent WAL backends including their rollover and final fence.
Usage: python3 bench/segment_writes.py /writable/test/volume [rounds]
Maximum payload per fresh trial is 20 MiB. Serial private WAL calls isolate
segment cost; the end-to-end concurrent writer benchmark is separate.
"""
from pathlib import Path
import os, subprocess, sys, tempfile
root=Path(__file__).resolve().parents[1]
volume=Path(sys.argv[1]);volume.mkdir(exist_ok=True,parents=True)
rounds=int(sys.argv[2]) if len(sys.argv)>2 else 4
with tempfile.TemporaryDirectory() as tmp:
    tmp=Path(tmp)
    (tmp/'Cargo.toml').write_text('[package]\nname="segment-writes"\nversion="0.0.0"\nedition="2024"\n[workspace]\n[features]\noffset-cut=[]\ngroup-sync=[]\npreflush-cut=[]\n[dependencies]\ncrc32fast="1.5"\n[[bin]]\nname="sample"\npath="'+str(root/'bench/segment_writes.rs')+'"\n')
    binaries={}
    for off in (False,True):
        subprocess.run(['cargo','build','--release','--quiet','--target-dir',str(tmp/'target'),*(['--features','offset-cut'] if off else [])],cwd=tmp,check=True)
        binary=tmp/str(off)
        binary.write_bytes((tmp/'target/release/sample').read_bytes());binary.chmod(0o700)
        binaries[off]=binary
    print('round,variant,mode,bytes,ops,segments,write_ns,write_plus_fence_ns,p99_ns,max_ns,reopen_ns',flush=True)
    for r in range(rounds):
        for mode in ('write','sync'):
            for size,ops in [(65536,256),(524288,32),(5242880,4)]:
                for off in ((False,True) if r%2==0 else (True,False)):
                    with tempfile.TemporaryDirectory(dir=volume) as d:
                        cp=subprocess.run([str(binaries[off]),d,mode,str(size),str(ops)],capture_output=True,text=True,check=True)
                        print(f'{r},{"offset" if off else "staged"},{mode},{cp.stdout.strip()}',flush=True)
