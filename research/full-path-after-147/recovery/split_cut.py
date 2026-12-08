"""One-root split-tail checkpoint experiment. Real files, synthetic fixed frozen image.
An acknowledged item is an independent, checksummed frame. The production format is untouched.
"""
import csv
import itertools
import os
import signal
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path


def record(data):
    return struct.pack("<II", len(data), zlib.crc32(data)) + data


def append(f, data, sync=True):
    f.write(record(data))
    if sync:
        os.fdatasync(f.fileno())


def records(f):
    out = []
    while h := f.read(8):
        if len(h) != 8:
            break
        n, crc = struct.unpack("<II", h)
        b = f.read(n)
        if len(b) != n:
            break
        assert crc == zlib.crc32(b)
        out.append(b)
    return out


def directory(path):
    fd = os.open(path, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def root(f, through, data, image):
    f.write(struct.pack("<QQ", through, len(image)))
    f.write(image)
    f.write(record(data))


def read(path, image):
    with (path/"root").open("rb") as f:
        generation, n = struct.unpack("<QQ", f.read(16))
        assert n == len(image) and f.read(n) == image
        rows = records(f)
    current = generation
    while (path/f"seg{current+1}").exists():
        current += 1
        with (path/f"seg{current}").open("rb") as f:
            rows += records(f)
    # Segments covered by a newly published root may still await unlink.
    return generation, current, rows[-1]


def seed(path, image, split):
    with (path/"root").open("xb", buffering=0) as f:
        root(f, 0, b"original", image)
        if not split:
            append(f, b"before", sync=False)
        os.fsync(f.fileno())
    if split:
        with (path/"seg1").open("xb", buffering=0) as f:
            append(f, b"before")
    directory(path)


def step(path, image, split, generation, current, previous, mutation, stop=None):
    # A serialized checkpointer prepares and persists the successor before the cut.
    # A recovered unfinished rotation can have multiple older live segments.
    started = time.monotonic_ns()
    def where(point):
        if point == stop:
            os.kill(os.getpid(), signal.SIGKILL)
    after = path/f"seg{current+1}" if split else path/"root"
    if split:
        with after.open("xb", buffering=0) as f:
            os.fsync(f.fileno())
        where("create")
        directory(path)
        where("prepared")
    capture = threading.Event()
    arrived = threading.Event()
    release = threading.Event()
    wrote = threading.Event()
    writer_times = []
    errors = []
    def writer():
        try:
            capture.wait()
            begin = time.monotonic_ns()
            arrived.set()
            release.wait()
            with after.open("ab", buffering=0) as f:
                append(f, mutation)
            writer_times.append((time.monotonic_ns()-begin)/1e6)
        except BaseException as e:
            errors.append(e)
        finally:
            wrote.set()
    worker = threading.Thread(target=writer)
    worker.start()
    capture.set()
    arrived.wait()
    with (path/"tmp").open("wb", buffering=0) as f:
        root(f, current if split else 0, previous, image)
        where("captured")
        if split:
            release.set()
            if stop is not None:
                wrote.wait()  # order the new ACK before deliberate root crash points
            where("ack_before_root")
        os.fsync(f.fileno())
        where("synced")
    os.replace(path/"tmp",path/"root")
    where("renamed")
    directory(path)
    where("published")
    if split:
        # Include older covered files left by a process killed after rename.
        for old in path.glob("seg*"):
            if int(old.name[3:]) <= current:
                old.unlink()
        where("unlinked")
        directory(path)
    else:
        release.set()
    checkpoint_elapsed = (time.monotonic_ns()-started)/1e6
    worker.join()
    if errors:
        raise errors[0]
    return checkpoint_elapsed,writer_times[0]


def main():
    if sys.argv[1] == "crash":
        path, stop, n = Path(sys.argv[2]),sys.argv[3],int(sys.argv[4])
        image = b"I"*n
        g,c,last=read(path,image)
        step(path,image,True,g,c,last,b"ack",stop)
        raise RuntimeError("crash point not reached")
    volume,dest=sys.argv[1:]
    with tempfile.TemporaryDirectory(dir=volume) as rootpath:
        for n in [128<<10,4<<20]:
            image=b"I"*n
            for stop in ("create","prepared","captured","ack_before_root","synced","renamed","published","unlinked"):
                with tempfile.TemporaryDirectory(dir=rootpath) as t:
                    path=Path(t)
                    seed(path,image,True)
                    p=subprocess.run([sys.executable,__file__,"crash",t,stop,str(n)])
                    assert p.returncode==-signal.SIGKILL,stop
                    g,c,last=read(path,image)
                    assert last == (b"before" if stop in ("create","prepared","captured") else b"ack"), stop
                    # A new rotation after any crash must cover all surviving older segments.
                    step(path,image,True,g,c,last,b"retry-ok")
                    g,c,last=read(path,image)
                    assert last==b"retry-ok" and c==g+1
                    step(path,image,True,g,c,last,b"third-ok")
                    g,c,last=read(path,image)
                    assert last==b"third-ok" and c==g+1
                    assert set(path.glob("seg*"))=={path/f"seg{c}"}
        with open(dest,"w") as out:
            w=csv.writer(out);w.writerow(["image","mutation","round","scheme","cp_ms","writer_ms"])
            for n,m in itertools.product([128<<10,4<<20,32<<20],[4096,256<<10]):
                image=b"I"*n; change=b"M"*m
                pairs=[]
                for r in range(6):
                    pair={}
                    for split in ([False,True] if r%2==0 else [True,False]):
                        with tempfile.TemporaryDirectory(dir=rootpath) as t:
                            path=Path(t);seed(path,image,split)
                            vals=step(path,image,split,0,int(split),b"before",change)
                            assert read(path,image)[2]==change
                            pair[split]=vals
                            w.writerow([n,m,r,int(split),*vals])
                    pairs.append(pair)
                for i,label in enumerate(["checkpoint","writer"]):
                    med=[statistics.median(p[k][i] for p in pairs) for k in (False,True)]
                    ratio=statistics.median(p[True][i]/p[False][i] for p in pairs)
                    print(n,m,label,"A/B ms",*med,"paired B/A",round(ratio,3))
            out.flush()
    print("16 SIGKILL windows, two more rotations after every crash, and 72 paired-arm reopen checks passed")


if __name__=="__main__":
    main()
