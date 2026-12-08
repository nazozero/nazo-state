"""Linux process-per-open paired A/B; generated fixtures stay on scratch, one case at a time on disk."""
import argparse
import collections
import csv
import ctypes
import fcntl
import hashlib
import mmap
import os
from pathlib import Path
import struct
import zlib
import random
import shutil
import subprocess
import tempfile

MODES=("original","capacity","scalar8","scalar","run","fold")
CASES=("tiny","adjacent","stream","tx","mixed","wide","barrier")

def residency(file,mode):
    with file.open("r+b") as f:
        if mode=="hot":
            while f.read(1<<20):
                pass
        else:
            os.posix_fadvise(f.fileno(),0,0,os.POSIX_FADV_DONTNEED)
        with mmap.mmap(f.fileno(),0,access=mmap.ACCESS_COPY) as m:
            n=(len(m)+mmap.PAGESIZE-1)//mmap.PAGESIZE
            vec=(ctypes.c_ubyte*n)()
            addr=ctypes.addressof(ctypes.c_char.from_buffer(m))
            if ctypes.CDLL(None,use_errno=True).mincore(ctypes.c_void_p(addr),ctypes.c_size_t(len(m)),vec):
                raise OSError(ctypes.get_errno(),"mincore")
            return sum(v&1 for v in vec),n

def fixture(original, site, case):
    file=site/"state.wal"
    if case in ("empty","one","few"):
        if not (site.parent/"tiny"/"state.wal").exists():
            (site.parent/"tiny").mkdir(exist_ok=True)
            subprocess.run([original,"make",site.parent/"tiny","tiny"],check=True)
        source=(site.parent/"tiny"/"state.wal").read_bytes()
        cut=8
        for _ in range({"empty":0,"one":1,"few":96}[case]):
            cut+=20+int.from_bytes(source[cut:cut+8],"little")
        file.write_bytes(source[:cut])
    elif case=="renewal":
        # Independent wire control: first pass cannot retain expired values.
        # Later permanent Renew requires reconstructing the body on pass two.
        def uint(x):
            buf=bytearray()
            while x>=128: buf.append((x&127)|128);x>>=7
            return bytes(buf)+bytes([x])
        def frame(op):
            body=b"\x01"+op
            return struct.pack("<QQI",len(body),(2**64-1)^len(body),zlib.crc32(body))+body
        with file.open("wb") as out:
            out.write(b"NZSTATE1")
            for i in range(1024):
                key=bytes([8])+i.to_bytes(8,"little")
                val=bytes([i&255])*4096
                out.write(frame(b"\0"+key+uint(len(val))+val+bytes([1,1,0])))
            for i in range(1024):
                key=bytes([8])+i.to_bytes(8,"little")
                out.write(frame(bytes([5])+key+uint(4096)+bytes([0])))
    else:
        subprocess.run([original,"make",site,case],check=True)

def main():
    p=argparse.ArgumentParser()
    for n in ["original","candidate","disk","output"]:
        p.add_argument(n,type=Path)
    p.add_argument("--rounds",type=int,default=7)
    p.add_argument("--modes",default=",".join(MODES))
    p.add_argument("--cases",default=",".join(CASES))
    p.add_argument("--cache",default="hot,cold")
    p.add_argument("--lock",type=Path,default=Path("/tmp/nma-bench.lock"))
    p.add_argument("--fixtures", type=Path)
    p.add_argument("--bin",action="append",default=[],metavar="MODE=EXECUTABLE")
    args=p.parse_args()
    alternatives={k:Path(v) for k,v in (s.split("=",1) for s in args.bin)}
    assert args.original.read_bytes()!=args.candidate.read_bytes()
    cases=args.cases.split(",");modes=args.modes.split(",")
    with tempfile.TemporaryDirectory() as stage, tempfile.TemporaryDirectory(dir=args.disk) as directory, args.output.open("w",newline="") as f, args.lock.open("a") as lock:
        root=Path(directory)
        writer=csv.writer(f,lineterminator="\n")
        writer.writerow("case,round,cache,mode,bytes,resident,pages,open_ns,cpu_ns,hwm_kib,drop_ns,drop_cpu_ns,digest".split(","))
        rng=random.Random(907428)
        expected={}
        for case in cases:
            site=(args.fixtures or Path(stage))/case
            site.mkdir(parents=True,exist_ok=True)
            if not (site/"state.wal").is_file():
                fixture(args.original,site,case)
            file=root/"state.wal"
            shutil.copyfile(site/"state.wal",file)
            with file.open("r+b") as out:
                os.fsync(out.fileno())
            size=file.stat().st_size
            for r in range(args.rounds):
                seq=[(mode,t) for mode in modes for t in args.cache.split(",")]
                rng.shuffle(seq)
                fcntl.flock(lock,fcntl.LOCK_EX)
                try:
                    for mode,t in seq:
                        resident,pages=residency(file,t)
                        assert resident==(pages if t=="hot" else 0),(case,t,resident,pages)
                        binary=alternatives.get(mode,args.original if mode=="original" else args.candidate)
                        shape="tiny" if case in ("empty","one","few") else ("mixed" if case=="renewal" else case)
                        row=subprocess.check_output([binary,"open",root,shape],env={**os.environ,"NAZO_WAL_ABLATION":mode},text=True).strip().split(",")
                        assert file.stat().st_size==size
                        assert len(row)==6 and expected.setdefault(case,row[-1])==row[-1]
                        writer.writerow([case,r,t,mode,size,resident,pages,*row])
                    f.flush()
                finally:
                    fcntl.flock(lock,fcntl.LOCK_UN)
            file.unlink()
if __name__=="__main__":
    main()
