#!/usr/bin/env python3
"""Process-kill fault tests, always on a warm kernel, never a power-cut test."""
import json
import multiprocessing as mp
import os
import signal
import tempfile
from pathlib import Path
import record_control as rc

W = 64
A, B = (b"A"*W, b"B"*W), (b"C"*W, b"D"*W)

def kill():
    os.kill(os.getpid(), signal.SIGKILL)

def child(d, kind, phase, conn):
    store = rc.Store(kind,d,W,2,False)
    store.recover()
    if phase == "before":
        kill()
    if phase == "torn":
        def partial(fd,payload,off):
            os.pwrite(fd,payload[:len(payload)//2],off)
            kill()
        rc.write_at = partial
    if phase == "presync":
        os.fdatasync = lambda fd: kill()
    if phase == "postsync":
        real = os.fdatasync
        def sync(fd):
            real(fd)
            kill()
        os.fdatasync = sync
    if phase.startswith("gc"):
        if phase == "gc_before_rename":
            os.replace = lambda *args: kill()
        elif phase == "gc_after_rename":
            rc.sync_dir = lambda directory: kill()
        store.compact()
        kill()
    store.apply(0,"setboth",B)
    conn.send("ack")
    kill()

def trial(root,kind,phase):
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        d=Path(tmp)
        store=rc.Store(kind,d,W,2,True)
        for _ in range(2):
            store.apply(0,"setboth",A)
        store.apply(1,"setboth",A)
        os.close(store.fd)
        r,w=mp.Pipe(False)
        p=mp.get_context("fork").Process(target=child,args=(d,kind,phase,w))
        p.start()
        w.close()
        p.join()
        assert p.exitcode == -signal.SIGKILL
        try:
            ack = r.poll() and r.recv() == "ack"
        except EOFError:
            ack = False
        r.close()
        assert ack == (phase=="ack")
        store=rc.Store(kind,d,W,2,False)
        state=store.recover()
        assert state[1] == A
        assert state[0] in (A,B)
        expected = A if phase in ("before","torn") or phase.startswith("gc") else B
        # A complete pre-sync write survives process death in this warm guest.
        assert state[0] == expected
        if phase.startswith("gc"):
            store.compact()
        os.close(store.fd)
        return ["old" if state[0]==A else "new",ack]

if __name__=="__main__":
    import sys
    root=Path(sys.argv[1])
    root.mkdir(exist_ok=True)
    out={}
    for kind in ("direct","aligned","packed"):
        phases=["before","torn","presync","postsync","ack"]
        if kind!="direct":
            phases+=["gc_before_rename","gc_after_rename","gc_after_dirsync"]
        out[kind]={p:trial(root,kind,p) for p in phases}
    print(json.dumps(out,sort_keys=True))
