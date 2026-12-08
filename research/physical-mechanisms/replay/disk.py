"""Repeat ordinary WAL reopens on a disk-backed directory, checking page residency."""
import argparse
import csv
import ctypes
import mmap
import os
from pathlib import Path
import random
import shutil
import subprocess
import tempfile

def residency(file, hot):
    with file.open("r+b") as f:
        if hot:
            while f.read(1024 * 1024):
                pass
        else:
            os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
        with mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_COPY) as mapping:
            count = (len(mapping) + mmap.PAGESIZE - 1) // mmap.PAGESIZE
            vector = (ctypes.c_ubyte * count)()
            address = ctypes.addressof(ctypes.c_char.from_buffer(mapping))
            call = ctypes.CDLL(None, use_errno=True).mincore
            if call(ctypes.c_void_p(address),ctypes.c_size_t(len(mapping)), vector):
                raise OSError(ctypes.get_errno(), "mincore")
            return sum(v & 1 for v in vector), count

def main():
    p = argparse.ArgumentParser()
    for field in ("original","candidate","data","disk","output"):
        p.add_argument(field, type=Path)
    args = p.parse_args()
    rng = random.Random(99338)
    with tempfile.TemporaryDirectory(dir=args.disk) as name, args.output.open("w") as f:
        path = Path(name)
        w = csv.writer(f, lineterminator="\n")
        w.writerow("case,round,cache,mode,resident,total_pages,open_ns,cpu_ns,hwm_kib,drop_ns,drop_cpu_ns,digest".split(","))
        for case in ("interleave","stream","tiny","barrier","tx"):
            file = path/"state.wal"
            shutil.copyfile(args.data/case/"state.wal", file)
            with file.open("r+b") as dest:
                os.fsync(dest.fileno())
            expected = None
            for r in range(7):
                trials = [(cache, mode) for mode in ("original","aa","borrow","borrow-slots") for cache in ("hot","cold")]
                rng.shuffle(trials)
                for cache,mode in trials:
                    resident, pages = residency(file, cache=="hot")
                    binary = args.original if mode=="original" else args.candidate
                    out = subprocess.check_output([binary,"open",path,case],text=True,env={**os.environ,"NAZO_REPLAY_STUDY":mode}).strip().split(",")
                    if expected is None: expected=out[-1]
                    assert expected==out[-1]
                    w.writerow([case,r,cache,mode,resident,pages,*out])
                f.flush()
            file.unlink()

if __name__ == "__main__":
    main()
