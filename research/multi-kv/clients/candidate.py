#!/usr/bin/env python3
"""Exact MGET payload/byte bounds, client interoperation, and existing durable gates."""
import hashlib
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import tempfile
import time

from common import ROOT,t,redis_client,binary_peer,response,cli_json,cli_error,py_error,out

MAX_BULK=512*1024
MAX_FRAME=1024*1024+4096
BINARY_KEY=b"k\x00\r\n\xff"
BINARY_VALUE=b"v\x00\r\n\xff"
LARGE=bytes(range(256))*(MAX_BULK//256)
SMALL=b"u"*4061
EXACT_WIRE=b"*3\r\n"+t.bulk(LARGE)+t.bulk(LARGE)+t.bulk(SMALL)
assert len(EXACT_WIRE)==MAX_FRAME
ARRAY_ERR=("-","ERR array reply exceeds service limit")
NATIVE_ERR=("-","ERR value exceeds service limit")

def seed(r):
    assert r.set("first",LARGE)
    assert r.set("fill",SMALL)
    assert r.set("over",SMALL+b"x")
    assert r.set("empty",b"")
    assert r.set("small",b"alpha")
    assert r.set(BINARY_KEY,BINARY_VALUE)

def verify(r):
    assert r.mget("missing","small","empty",BINARY_KEY,"small")==[None,b"alpha",b"",BINARY_VALUE,b"alpha"]
    assert r.mget("first","first","fill")==[LARGE,LARGE,SMALL]
    assert r.mget("first")==[LARGE]

def upstream_clients(port,r):
    rows=[]
    for engine,cli in t.CLI.items():
        args=["MGET","small","missing","empty","small"]
        assert cli_json(cli,port,args)==["alpha",None,"","alpha"]
        s=t.frame(b"SET",BINARY_KEY,BINARY_VALUE)+t.frame(b"MGET",b"missing",BINARY_KEY,b"empty",BINARY_KEY)
        pipe=t.check_pipe(cli,port,s,2,True)
        assert r.mget(BINARY_KEY,b"missing",BINARY_KEY)==[BINARY_VALUE,None,BINARY_VALUE]
        bad={"mget_zero":cli_error(cli,port,["MGET"]), "mset":cli_error(cli,port,["MSET","small","changed","new","created"]),
             "multi_del":cli_error(cli,port,["DEL","small","empty"])}
        assert r.mget("small","new","empty")==[b"alpha",None,b""]
        rows.append(dict(cli=engine,cli_elf=t.digest(cli),array=["alpha",None,"","alpha"],pipe=pipe,rejections=bad))
    return rows

def count_keys(port,r):
    assert r.mget(["missing"]*63)==[None]*63
    expected=[b"alpha" if i%2==0 else None for i in range(63)]
    names=["small" if i%2==0 else "missing" for i in range(63)]
    assert r.mget(names)==expected
    arity=py_error(lambda:r.execute_command("MGET"),"wrong number")
    with binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(t.frame(b"MGET",*([b"small"]*64))+t.frame(b"PING"))
        denial=response(q)
        assert denial[0]=="-" and "invalid or oversized multibulk count" in denial[1],denial
        assert q.read(1)==b""
    with binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(b"*3\r\n$3\r\nSET\r\n$3\r\nbig\r\n$524289\r\n")
        bulk_denial=response(q)
        assert bulk_denial[0]=="-" and "bulk size exceeds limit" in bulk_denial[1]
        assert q.read(1)==b""
    assert r.ping() and r.mget("small")==[b"alpha"]
    return dict(valid=[1,63],arity_zero=arity,keys64=denial,outsize_bulk_request=bulk_denial)

def exact_boundary(port,r):
    with binary_peer(port) as s,s.makefile("rb") as q:
        mixed=t.frame(b"PING")+t.frame(b"MGET",b"first",b"first",b"fill")+t.frame(b"PING")
        s.sendall(mixed)
        assert q.read(7)==b"+PONG\r\n"
        observed=q.read(MAX_FRAME)
        assert observed==EXACT_WIRE
        assert q.read(7)==b"+PONG\r\n"
        s.sendall(t.frame(b"MGET",b"first",b"first",b"over")+t.frame(b"MGET",b"small",b"missing")+t.frame(b"PING"))
        assert response(q)==ARRAY_ERR
        assert response(q)==[b"alpha",None]
        assert response(q)==("+","PONG")
    message=py_error(lambda:r.mget("first","first","over"),"array reply exceeds")
    assert r.mget("first","first","fill")==[LARGE,LARGE,SMALL]
    return dict(exact_bytes=MAX_FRAME,exact_sha256=hashlib.sha256(observed).hexdigest(),
                rejected_bytes=MAX_FRAME+1,error=message,following_pipeline_stays_aligned=True)

def fragments(port):
    w=t.frame(b"MGET",BINARY_KEY,b"missing",b"small",BINARY_KEY)
    marks=[1,3,4,8,10,13,len(w)-2,len(w)-1]
    for i in marks:
        with binary_peer(port) as s,s.makefile("rb") as q:
            s.sendall(w[:i])
            ready,_,_=select.select([s],[],[],.015)
            assert not ready,i
            s.sendall(w[i:]+t.frame(b"PING"))
            assert response(q)==[BINARY_VALUE,None,b"alpha",BINARY_VALUE]
            assert response(q)==("+","PONG")
    with binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(w+b"\r\n"+t.frame(b"MGET",b"empty"))
        s.shutdown(socket.SHUT_WR)
        assert response(q)==[BINARY_VALUE,None,b"alpha",BINARY_VALUE]
        assert response(q)==[b""]
        assert q.read(1)==b""
    return dict(cuts=marks,halfclose_complete=True)

def expiry(r):
    # Observe actual wire reads on both sides of one shared absolute deadline.
    # This shows consistent output for two same-deadline keys in the loopback service;
    # the independent core snapshot proof still comes from the forced boundary test.
    seen={}
    for rep in range(4):
        now=int(time.time()*1000)
        at=now+80
        assert r.execute_command("SET","ttl-a","A","PXAT",at)
        assert r.execute_command("SET","ttl-b","B","PXAT",at)
        end=time.monotonic()+.8
        live=dead=0
        while time.monotonic()<end:
            reply=r.mget("ttl-a","ttl-b","ttl-a","ttl-b","ttl-missing")
            if reply==[b"A",b"B",b"A",b"B",None]:
                live+=1
                time.sleep(.001)
            elif reply==[None]*5:
                dead+=1
                if live:
                    break
            else:
                raise AssertionError(("split TTL observation",reply))
        assert live and dead,(rep,live,dead)
        seen[str(rep)]=dict(live=live,expired=dead,split=0)
    return seen

def tx_queued(local,peer):
    for row in Path("/proc/net/tcp").read_text().splitlines()[1:]:
        f=row.split()
        if int(f[1].split(":")[1],16)==local and int(f[2].split(":")[1],16)==peer:
            return int(f[4].split(":")[0],16)
    return 0

def slow_reader(port,r):
    with binary_peer(port,4096) as s,s.makefile("rb") as q:
        n=8
        command=t.frame(b"MGET",b"first",b"first",b"fill")
        s.sendall(command*n+t.frame(b"SET",b"slow-suffix",b"yes"))
        peer=s.getsockname()[1]
        deadline=time.monotonic()+3
        while time.monotonic()<deadline:
            queued=tx_queued(port,peer)
            if queued>65536:
                break
            time.sleep(.005)
        else:
            raise AssertionError(("no observed socket output queue",queued))
        assert r.ping() and r.mget("small","slow-suffix")==[b"alpha",None]
        s.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,262144)
        for _ in range(n):
            assert q.read(MAX_FRAME)==EXACT_WIRE
        assert response(q)==("+","OK")
        assert r.mget("slow-suffix")==[b"yes"]
    return dict(queued_payload_bytes=queued,large_replies=n,independent_peer_progress=True,
                suffix_deferred_then_executed=True,body_bytes_verified=n*MAX_FRAME)

def validate_mode(mode):
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=ROOT/"out") as tmp:
        db=Path(tmp)
        with t.server("candidate",mode,db) as (port,p),redis_client(port) as r:
            seed(r)
            verify(r)
            record=dict(mode=mode,elf=t.digest(t.CAND),redis_py="6.4.0",
                        cli=upstream_clients(port,r), key_bounds=count_keys(port,r),
                        reply_bounds=exact_boundary(port,r), fragmented_pipeline=fragments(port),
                        expiry_snapshot=expiry(r),slow_reader=slow_reader(port,r),checks_passed=True)
            faults={"mset":py_error(lambda:r.mset({"small":"wrong","new":"bad"}),"unknown command"),
                    "multi_del":py_error(lambda:r.delete("small","empty"),"wrong number")}
            assert r.mget("small","empty","new")==[b"alpha",b"",None]
            record["unimplemented_writes"]=faults
            if mode=="sync":
                assert r.set("durable-ttl",b"keep",px=120000)
                t0=r.pttl("durable-ttl")
                wal=db/"state.wal"
                before=t.digest(wal)
                verify(r)
                assert t.digest(wal)==before
                p.kill()
                assert p.wait(timeout=5)==-9
            else:
                return record
        with t.server("candidate","sync",db) as (port,_),redis_client(port) as r:
            verify(r)
            assert r.mget("durable-ttl","slow-suffix","new")==[b"keep",b"yes",None]
            assert 0<r.pttl("durable-ttl")<=t0
            assert t.digest(wal)==before
            record["sync_reopen"]=dict(signal="SIGKILL",acked_values_verified=True,
                                       live_ttl_preserved=True,read_only_wal_sha256=before)
        return record

def native_oversize():
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=ROOT/"out") as tmp:
        db=Path(tmp)/"db"
        fixture=ROOT/"native-fixture"
        subprocess.run([str(fixture),str(db)],check=True,timeout=6)
        wal=db/"state.wal"
        pre=t.digest(wal)
        with t.server("candidate","sync",db) as (port,_),redis_client(port) as r:
            assert r.exists("big-native")==1
            with binary_peer(port) as s,s.makefile("rb") as q:
                s.sendall(t.frame(b"MGET",b"small",b"big-native")+
                          t.frame(b"MGET",b"small",b"missing")+t.frame(b"PING"))
                assert response(q)==NATIVE_ERR
                assert response(q)==[b"valid",None]
                assert response(q)==("+","PONG")
            assert r.exists("big-native")==1
        assert t.digest(wal)==pre
        return dict(value_bytes=MAX_BULK+1,reply=NATIVE_ERR,following_pipeline_preserved=True,
                    wal_sha256=pre,fixture_elf=t.digest(fixture))

def durable_eio():
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=ROOT/"out") as tmp:
        q=Path(tmp)
        db=q/"db"
        db.mkdir()
        gate,log=q/"gate",q/"sync.log"
        env=dict(LD_PRELOAD=str(t.PROBE),NAZO80_GATE=str(gate),NAZO80_LOG=str(log),NAZO80_FAIL="1")
        wire=(t.frame(b"SET",b"uncertain",b"x")+b"\r\n"+
              t.frame(b"MGET",b"uncertain",b"suffix")+t.frame(b"SET",b"suffix",b"bad")+
              b"\r\n"+t.frame(b"ECHO",b"sentinel"))
        with t.server("candidate","sync",db,env) as (port,p):
            with binary_peer(port) as s,s.makefile("rb") as sock:
                gate.touch()
                s.sendall(wire)
                first=response(sock)
                assert first==("-","MISCONF storage operation failed")
                assert sock.read(1)==b""
                p.kill()
                assert p.wait(timeout=5)==-9
        spans=[list(map(int,x.split(","))) for x in log.read_text().splitlines()]
        assert len(spans)==1 and spans[0][3:]==[0,-1]
        wal=(db/"state.wal").read_bytes()
        assert wal[:8]==b"NZSTATE1" and len(wal)==28+int.from_bytes(wal[8:16],"little")
        with t.server("candidate","sync",db) as (port,_),redis_client(port) as r:
            assert r.mget("uncertain","suffix")==[b"x",None]
        return dict(one_sync=True,real_rc=0,reported_rc=-1,wal_records=1,recovered=["x",None],
                    suffix_mget_has_no_frame=True,wal_sha256=t.digest(db/"state.wal"))

if __name__=="__main__":
    os.sched_setaffinity(0,{t.CLIENT})
    for mode in ("memory","sync"):
        out(ROOT/(mode+".json"),validate_mode(mode))
        print(mode,"pass",flush=True)
    out(ROOT/"native.json",native_oversize())
    out(ROOT/"eio.json",durable_eio())
    print("native oversized and EIO pass",flush=True)

