#!/usr/bin/env python3
"""Corrupt copies of explicitly acknowledged data and reopen the real store."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys

test,out=map(Path,sys.argv[1:])
test=test.resolve()
out=out.resolve()
out.mkdir()
os.environ["NAZO_STUDY_WAL_ROUTE"]="worker"

def invoke(path,engine,phase):
    done=subprocess.run([test,path,engine,phase],capture_output=True,text=True,check=True,timeout=30)
    assert not done.stderr
    return json.loads(done.stdout)

results=[]
for mode in ("plain","worker"):
    original=out/mode
    receipt=invoke(original,mode,"write")
    assert receipt["closed"] and receipt["acks"]==2
    assert invoke(original,mode,"read")=={"ok":True,"values":[1,2]}
    aid,bid=receipt["a_file"],receipt["b_file"]
    files=[Path(n) for n in receipt["files"]]
    left=receipt["before"][aid]
    original_data=(original/files[aid]).read_bytes()
    old_size=len(original_data)
    n,inv,crc=struct.unpack_from("<QQI",original_data,left)
    assert n>1 and inv == n ^ ((1<<64)-1)
    assert left+20+n==receipt["after_a"][aid]
    b_sha=hashlib.sha256((original/files[bid]).read_bytes()).hexdigest()
    for fault in ("legal-eof","partial-a","bad-a-crc"):
        clone=out/f"{mode}-{fault}"
        shutil.copytree(original,clone)
        target=clone/files[aid]
        with target.open("r+b") as f:
            if fault=="legal-eof":
                f.truncate(left)
            elif fault=="partial-a":
                f.truncate(left+20+n//2)
            else:
                f.seek(left+20)
                x=f.read(1)
                f.seek(left+20)
                f.write(bytes([x[0]^32]))
                assert target.stat().st_size==old_size
            f.flush()
            os.fsync(f.fileno())
        after_injection=target.stat().st_size
        b_unchanged=hashlib.sha256((clone/files[bid]).read_bytes()).hexdigest()==b_sha
        reopened=invoke(clone,mode,"read")
        if fault=="bad-a-crc":
            assert reopened=={"ok":False,"kind":"InvalidData","error":"journal frame checksum mismatch"}
        elif mode == "worker":
            assert reopened == {"ok":False, "kind":"InvalidData", "error":"missing durable predecessor in another journal"}, reopened
            assert b_unchanged
        else:
            assert reopened == {"ok":True, "values":[0,0]}
        results.append(dict(mode=mode,fault=fault,reopen=reopened,b_file_unchanged=b_unchanged,
                           a_bytes_before=old_size,a_bytes_injected=after_injection,
                           a_bytes_reopened=target.stat().st_size,**receipt))
(out/"receipt.json").write_text(json.dumps(dict(
    elf_sha256=hashlib.sha256(test.read_bytes()).hexdigest(),cases=results),indent=2)+"\n")
