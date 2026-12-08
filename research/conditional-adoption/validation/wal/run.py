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
    args=p.parse_args()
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
                subprocess.run([args.original,"make",site,case],check=True)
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
                        binary=args.original if mode=="original" else args.candidate
                        row=subprocess.check_output([binary,"open",root,case],env={**os.environ,"NAZO_WAL_ABLATION":mode},text=True).strip().split(",")
                        assert file.stat().st_size==size
                        assert len(row)==6 and expected.setdefault(case,row[-1])==row[-1]
                        writer.writerow([case,r,t,mode,size,resident,pages,*row])
                    f.flush()
                finally:
                    fcntl.flock(lock,fcntl.LOCK_UN)
            file.unlink()
if __name__=="__main__":
    main()
