"""Connection backpressure with both multi-key writes queued after large replies."""
import argparse
import json
import os
from pathlib import Path
import tempfile
import time

from common import binary_peer, redis_client, response, t

VALUE = b"v" * (256 * 1024)
OLD = [b"old", b"old", b"old", b"old"]
NEW = [b"x", b"y", None, None]
KEYS = [b"p0", b"p1", b"d0", b"d1"]


def tx_queue(port, client_port):
    for row in Path("/proc/net/tcp").read_text().splitlines()[1:]:
        _, local, peer, _, queues, *_ = row.split()
        if int(local.split(":")[1], 16)==port and int(peer.split(":")[1],16)==client_port:
            return int(queues.split(":")[0],16)
    return 0


def one(mode, disconnect, negative):
    with tempfile.TemporaryDirectory() as path:
        folder=Path(path)
        with t.server("candidate",mode,folder) as (port,_), redis_client(port) as r:
            for k in KEYS: assert r.set(k,b"old")
            assert r.set(b"large",VALUE)
            with binary_peer(port,8192) as s, s.makefile("rb") as stream:
                batch = t.frame(b"MGET",b"large",b"large")*16 + b"\r\n"*130
                batch += t.frame(b"MSET", b"p0",b"x",b"p1",b"y")
                batch += t.frame(b"DEL",b"d0",b"d1",b"d0") + t.frame(b"MGET",*KEYS)
                s.sendall(batch)
                end=time.monotonic()+4
                queued=0
                while time.monotonic()<end:
                    queued=tx_queue(port,s.getsockname()[1])
                    if queued>65536: break
                    time.sleep(.005)
                assert queued>65536
                assert r.ping() and r.mget(KEYS)==OLD
                if not disconnect:
                    for _ in range(16): assert response(stream)==[VALUE,VALUE]
                    if negative:
                        assert response(stream)==("-","ERR unknown command")
                        assert response(stream)==("-","ERR wrong number of arguments")
                    else:
                        assert response(stream)==("+","OK") and response(stream)==2
                    assert response(stream)==(OLD if negative else NEW)
            if disconnect: time.sleep(.1)
            expected=OLD if negative or disconnect else NEW
            assert r.mget(KEYS)==expected
        if mode=="sync":
            with t.server("candidate",mode,folder) as (port,_), redis_client(port) as r:
                assert r.mget(KEYS)==expected
        return dict(mode=mode,disconnect=disconnect,observed_kernel_tx_bytes=queued,
                    checked_queued_array_replies=0 if disconnect else 16,
                    independent_ping=True,state_verified=True,reopen=mode=="sync")


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--binary",type=Path,required=True)
    p.add_argument("--predecessor",action="store_true")
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    t.SERVERS["candidate"]=a.binary.resolve()
    os.sched_setaffinity(0,{t.CLIENT})
    with t.timing_lock():
        rows=[one(mode,disc,a.predecessor) for mode in ("memory","sync") for disc in (False, True)]
    with a.output.open("x") as out:
        json.dump(dict(elf=t.digest(a.binary),predecessor=a.predecessor,rows=rows),out,indent=2)
        out.write("\n")
