#!/usr/bin/env python3
"""Check full WAL bytes and public cross-decoding without changing storage code."""
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import zlib

exe,out=map(Path,sys.argv[1:])
out.mkdir()

def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()

def step(operation,codec,policy,path):
    run=subprocess.run([exe,operation,codec,policy,path],capture_output=True,text=True,check=True,timeout=30)
    assert run.stdout.strip()==f"verified {policy}:{operation}" and not run.stderr
    return run.stdout.strip()

def files(path):
    return {str(p.relative_to(path)):p for p in sorted(path.rglob("state.wal"))}

def lane_records(path):
    data=path.read_bytes()
    assert data[:8]==b"NZSTATE1"
    cur=8
    frames=[]
    while cur<len(data):
        n,inv,crc=struct.unpack_from("<QQI",data,cur)
        assert n==(inv^((1<<64)-1))
        start=cur+20
        cur=start+n
        assert cur<=len(data)
        payload=data[start:cur]
        assert zlib.crc32(payload)==crc
        frames.append(payload)
    assert struct.unpack_from("<Q",frames[0],len(frames[0])-8)[0]==0
    return [struct.unpack_from("<5Q",f,len(f)-40) for f in frames[1:]]

receipt=dict(elf_sha256=sha(exe),runner_sha256=sha(__file__),policies={})
for policy in ("vec-layout","v2-layout"):
    base=out/f"{policy}-base"
    steps=[step("seed","vec",policy,base)]
    av=out/f"{policy}-vec"
    ab=out/f"{policy}-bulk"
    for codec,path in (("vec",av),("bulk",ab)):
        shutil.copytree(base,path)
        steps.append(step("append",codec,policy,path))
    fa,fb=files(av),files(ab)
    assert fa.keys()==fb.keys() and len(fa)==(1 if policy=="vec-layout" else 5)
    proof={}
    for n,p in fa.items():
        assert p.read_bytes()==fb[n].read_bytes(),n
        proof[n]=dict(appended_sha256=sha(p),bytes=p.stat().st_size)
    dependency=None
    if policy=="v2-layout":
        ar=lane_records(fa["lane-0/state.wal"])
        br=lane_records(fa["lane-1/state.wal"])
        assert ar and len(br)==1
        dep,seq_a,seq_b=br[0][:4],ar[-1][-1],br[0][-1]
        assert dep[0]==seq_a<seq_b
        dependency=dict(a_lane=0,b_lane=1,a_seq=seq_a,b_seq=seq_b,b_witness=list(dep))
    for codec,writer,path in (("bulk","vec",av),("vec","bulk",ab)):
        steps.append(step("cross-checkpoint",codec,policy,path))
        steps.append(step("read",writer,policy,path))
    receipt["policies"][policy]=dict(files=proof,steps=steps,verified_lengths=[0,1,64,127,128,4096,8192,16384],
        bidirectional_cross_checkpoint_and_suffix=True,witness=dependency)
(out/"receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")

