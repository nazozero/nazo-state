"""Production ordinary WAL reopen. Run: python3 research/compact-wal/reopen.py OUT.csv DISK_DIR
Cargo builds the adjacent consumer as a temporary workspace example. Both arms use the same ELF.
"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import rescue as model

prior = model.prior
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def renew(k, d, size):
    return b"\x01\x05" + prior.length(k) + prior.var(size) + prior.times(d)


def special(full, delta, case):
    wide = case.startswith("transient")
    n, old_size = (131072, 32) if wide else (128, 262144)
    initial = bytes([17]) * old_size
    new = bytes([231]) * (old_size if case == "old-equal" else 1)
    rows = {}
    with full.open("wb") as a, delta.open("wb") as b:
        for f in (a, b):
            f.write(model.MAGIC)
            # A real multi-operation checkpoint-style frame, streamed by the opener.
            p = bytearray(prior.var(n))
            for i in range(n):
                k = i.to_bytes(4, "big")
                p.extend(prior.put(k, initial, prior.PAST)[1:])
            prior.frame(f, p)
            del p
        if not wide:
            # Old timed-field offset is outside the final tiny image.
            for i in range(n):
                k = i.to_bytes(4, "big")
                p = b"\x01\x04" + prior.length(k) + prior.var(old_size-2) + prior.var(prior.PAST) + b"\x00" + prior.length(b"A")
                for f in (a,b): prior.frame(f,p)
            for i in range(n):
                k = i.to_bytes(4, "big")
                for f in (a,b): prior.frame(f,b"\x01\x01"+prior.length(k))
            for i in range(n):
                k = i.to_bytes(4, "big")
                for f in (a,b): prior.frame(f,prior.put(k,new,prior.PAST))
        final = initial if wide else new
        for i in range(n):
            k = i.to_bytes(4, "big")
            prior.frame(a,prior.put(k,final,None))
            prior.frame(b,renew(k,None,len(final)))
            rows[k] = final, None
        if wide:
            for i in range(1 if case=="transient-one" else 0,n):
                k=i.to_bytes(4,"big")
                for f in (a,b): prior.frame(f,b"\x01\x01"+prior.length(k))
                del rows[k]
        else:
            # Final selected row generations also get a real bounded field redo.
            for i in range(n):
                k=i.to_bytes(4,"big")
                p=b"\x01\x03"+prior.length(k)+prior.var(0)+prior.length(b"R")
                for f in (a,b): prior.frame(f,p)
                rows[k]=b"R"+final[1:],None
    return n,len(rows),model.digest(rows)


def run(binary, args):
    args.disk.mkdir(parents=True,exist_ok=True)
    with args.output.open("w",newline="") as f:
        w=csv.writer(f)
        w.writerow("case cache round policy wal_bytes rows wall_ns cpu_ns peak_KiB sha256".split())
        for case in args.cases.split(","):
            with tempfile.TemporaryDirectory(dir=args.disk) as t:
                tmp=Path(t)
                full,delta=tmp/"full",tmp/"delta"
                if case in ("old-tiny","old-equal","transient-none","transient-one"):
                    n,expected_rows,digest=special(full,delta,case)
                else:
                    size=32 if case=="wide-none" else 16384
                    n=131072 if case=="wide-none" else 2048
                    prior.expiry=lambda k,d:renew(k,d,size)
                    expected_rows,digest=model.build(full,delta,case)
                for cache in (("warm","evict") if case=="sparse" else ("warm",)):
                    for rnd in range(args.rounds):
                        arms=[("full",full),("renew",delta)]
                        for pol,p in (arms if rnd%2==0 else arms[::-1]):
                            with tempfile.TemporaryDirectory(dir=tmp) as dest:
                                path=Path(dest)/"state.wal"
                                os.link(p,path)
                                with path.open("rb") as pf:
                                    os.fsync(pf.fileno())
                                    if cache=="evict":
                                        os.posix_fadvise(pf.fileno(),0,0,os.POSIX_FADV_DONTNEED)
                                dump=Path(dest)/"rows"
                                line=subprocess.check_output([binary,dest,str(n),dump],text=True)
                                row=line.strip().split(",")
                                with dump.open("rb") as r:
                                    actual=hashlib.file_digest(r,"sha256").hexdigest()
                                assert actual==digest and int(row[0])==expected_rows,(case,pol,row,actual,digest)
                                w.writerow([case,cache,rnd,pol,p.stat().st_size,*row,actual]);f.flush()


def main():
    a=argparse.ArgumentParser()
    a.add_argument("output",type=Path);a.add_argument("disk",type=Path)
    a.add_argument("--rounds",type=int,default=4)
    a.add_argument("--binary",type=Path)
    a.add_argument("--cases",default="none,sparse,all,revivals,wide-none,transient-none,transient-one,old-tiny,old-equal")
    args=a.parse_args()
    if args.binary:
        return run(args.binary,args)
    ex=ROOT/"examples"/"compact_reopen_probe.rs"
    with ex.open("x") as f: f.write((HERE/"reopen.rs").read_text())
    try:
        build=subprocess.run(["cargo","build","--release","--locked","--features","fixed-clock","--example",ex.stem,"--message-format=json"],
                          cwd=ROOT,text=True,stdout=subprocess.PIPE,check=True)
        binary=next(o["executable"] for l in build.stdout.splitlines()
                    if (o:=json.loads(l)).get("executable") and o["target"]["name"]==ex.stem)
    finally:
        ex.unlink()
    run(binary,args)


if __name__=="__main__":
    main()

