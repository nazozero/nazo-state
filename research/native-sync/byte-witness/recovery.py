#!/usr/bin/env python3
from pathlib import Path
import hashlib
import json
import subprocess
import sys

exe,out=map(Path,sys.argv[1:])
out.mkdir()
db=out/"db"

def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def call(mode):
    r=subprocess.run([exe,mode,db],capture_output=True,text=True,check=True,timeout=60)
    assert not r.stderr
    return r.stdout

def files():
    return {str(p.relative_to(db)):dict(sha256=sha(p),bytes=p.stat().st_size) for p in sorted(db.rglob("state.wal"))}

assert not call("seed")
image=files()
assert len(image)==5
assert all(image[f"lane-{i}/state.wal"]["bytes"]>900000 for i in range(4))
rows=[]
for rep in range(6):
    for arm in (("vec","bulk") if rep%2==0 else ("bulk","vec")):
        result=json.loads(call(arm))
        assert result["verified_keys"]==128 and files()==image
        rows.append(dict(rep=rep,codec=arm,**result))
(out/"receipt.json").write_text(json.dumps(dict(elf_sha256=sha(exe),files=image,history_ops=1024,
     input_value_bytes=4096,runner_sha256=sha(Path(__file__)),same_image_unchanged=True,rows=rows),indent=2)+"\n")

