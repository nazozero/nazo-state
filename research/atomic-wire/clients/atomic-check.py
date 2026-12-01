#!/usr/bin/env python3
"""21002 executable driver. Verify command contracts and separate fault scopes."""
import argparse
import errno
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import select
import socket
import tempfile
import time
import zlib

import redis

Q=Path(__file__).resolve().parent
PREVIOUS=Path(os.environ.get("NAZO_ATOMIC_20901",Q.parent/"nazo-multi-kv-20901"))
STAGE=Path(os.environ.get("NAZO_ATOMIC_STAGE83",Q.parent/"nazo-stage83-sync"))

def load(name,path):
    m=importlib.util.spec_from_file_location(name,path)
    v=importlib.util.module_from_spec(m)
    m.loader.exec_module(v)
    return v

old=load("multi_kv_helpers",PREVIOUS/"common.py")
t=old.t
w=load("wire83",STAGE/"wire83.py")
t.SERVERS["frozen"]=Q/"old/target/release/nazo-state-server"
PROBE=Q/"fault.so"
MAX_FRAME=1024*1024+4096
BIG=bytes(range(256))*2048
K=b"k\x00\r\n\xff"
V=b"binary\x00\r\n\xff"

def mset(r,*flat):
    return r.execute_command("MSET",*flat)

def pairs(n,tag):
    return [(f"{tag}{i:02d}".encode(),f"v{i:02d}".encode()) for i in range(n)]

def flatten(xs):
    return [s for kv in xs for s in kv]

def protocol_reject(port, req):
    with old.binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(req)
        r=old.response(q)
        assert r[0]=="-" and r[1].startswith("ERR Protocol error:"),r
        assert q.read(1)==b""
    return list(r)

def cli_workflows(port,r,engine=None):
    rows=[]
    for a,cli in t.CLI.items():
        if engine is not None and a!=engine:
            continue
        t.exact(cli,port,["MSET","left","first","right","second","left","final"],b"OK\n")
        assert old.cli_json(cli,port,["MGET","right","left","left","missing"])==["second","final","final",None]
        rv=t.exact(cli,port,["DEL","left","missing","left","right"],b"2\n")
        assert r.mget("left","right")==[None,None]
        commands=(t.frame(b"MSET",K,V,b"empty",b"",K,V+b"2")+
                  t.frame(b"MGET",b"empty",K,b"missing",K)+
                  t.frame(b"DEL",K,b"missing",K,b"empty"))
        pipe=t.check_pipe(cli,port,commands,3,True)
        assert r.mget(K,b"empty")==[None,None]
        assert mset(r,K,V,b"empty",b"")
        assert r.mget(b"empty",K,b"missing",K)==[b"",V,None,V]
        assert r.delete(K,K,b"empty")==2
        bad=old.cli_error(cli,port,["MSET","odd","never","dangling"])
        assert r.mget("odd","dangling")==[None,None]
        rows.append(dict(cli=a,cli_elf=t.digest(cli),del_duplicate=rv.stdout.decode().strip(),
                         pipe=pipe,odd_error=bad,binary_and_empty_exact=True))
    return rows

def semantics(port,r):
    assert r.set("overwrite","old",px=120000)
    assert mset(r,b"overwrite",b"first",b"second",b"new",b"overwrite",b"last")
    assert r.mget("overwrite","second")==[b"last",b"new"]
    assert r.pttl("overwrite")==-1
    err=old.py_error(lambda:mset(r,b"overwrite",b"bad",b"dangling"),"wrong number")
    assert r.mget("overwrite","dangling")==[b"last",None]
    with old.binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(t.frame(b"MSET",b"overwrite",b"bad",b"dangling")+
                  t.frame(b"MGET",b"overwrite",b"dangling")+t.frame(b"PING"))
        v=old.response(q)
        assert v[0]=="-" and "wrong number" in v[1].lower(),v
        assert old.response(q)==[b"last",None]
        assert old.response(q)==("+","PONG")
    # Expired logical deletion is a distinct return from a live physical removal.
    assert r.set("ttl-expired",b"old",px=1)
    assert r.set("ttl-live",b"live",px=120000)
    time.sleep(.03)
    assert r.delete("ttl-expired","ttl-live","missing","ttl-live","ttl-expired")==1
    assert r.mget("ttl-expired","ttl-live","missing")==[None]*3
    assert r.mset({"pm1":"small","pm2":"one"})
    assert r.delete("pm1","pm1","pm2","missing")==2
    return dict(last_value_and_ttl_clear=True,odd_error=err,pipeline_suffix_state_exact=True,
                expired_missing_repeat_removed=1,standard_mset_and_multi_del=True)

def make_large(which, extra=0):
    first=which+b"-left"
    second=which+b"-right"
    tail=which+b"-tail"
    size=MAX_FRAME-len(t.frame(b"MSET",first,BIG,second,BIG,tail,b""))-3+extra
    assert 1000<=size<=9999,size
    value=b"T"*size
    full=t.frame(b"MSET",first,BIG,second,BIG,tail,value)
    assert len(full)==MAX_FRAME+extra
    return full,first,second,tail,value

def bounds(port,r,bounded):
    results={}
    for n in (31,32):
        p=pairs(n,f"pair{n}-")
        flat=flatten(p)
        names,values=zip(*p)
        if bounded and n==32:
            results["mset32"]=protocol_reject(port,t.frame(b"MSET",*flat))
            assert r.mget(names)==[None]*n
        else:
            assert mset(r,*flat)
            assert r.mget(names)==list(values)
            results[f"mset{n}"]="ok"
    for n in (63,64):
        p=pairs(n,f"del{n}-")
        for i in range(0,len(p),31):
            assert mset(r,*flatten(p[i:i+31]))
        keys,values=zip(*p)
        if bounded and n==64:
            results["del64"]=protocol_reject(port,t.frame(b"DEL",*keys))
            assert r.mget(keys[:-1])==list(values[:-1]) and r.get(keys[-1])==values[-1]
        else:
            assert r.delete(*keys)==n
            if bounded:
                assert r.mget(keys)==[None]*n
            else:
                assert r.mget(keys)==[None]*n
            results[f"del{n}"]="ok"
    wire,left,right,tail,value=make_large(b"exact")
    with old.binary_peer(port) as s,s.makefile("rb") as q:
        s.sendall(wire+t.frame(b"PING"))
        assert old.response(q)==("+","OK")
        assert old.response(q)==("+","PONG")
    assert r.mget(left,right)==[BIG,BIG]
    assert r.get(tail)==value
    results["frame_exact"]=dict(bytes=len(wire),sha256=hashlib.sha256(wire).hexdigest(),success=True)
    wire,left,right,tail,value=make_large(b"extra",1)
    if bounded:
        # Keep the full valid argument declaration in the socket while withholding
        # the rejected final body, so error/EOF is observable without unread bytes.
        prefix=wire[:-len(value)-2]
        results["frame_excess"]=dict(frame_bytes=len(wire),user_bytes_sent=len(prefix),
              response=protocol_reject(port,prefix))
        assert r.mget(left,right,tail)==[None,None,None]
    else:
        with old.binary_peer(port) as s,s.makefile("rb") as q:
            s.sendall(wire+t.frame(b"PING"))
            assert old.response(q)==("+","OK")
            assert old.response(q)==("+","PONG")
        assert r.mget(left,right)==[BIG,BIG] and r.get(tail)==value
        results["frame_excess"]=dict(frame_bytes=len(wire),accepted=True)
    return results

def fragments(port,r):
    req=t.frame(b"MSET",K,V,b"frag-other",b"data",K,V+b"end")
    cuts=(1,3,5,10,len(req)-2,len(req)-1)
    for n in cuts:
        assert r.delete(K,b"frag-other") in (0,2)
        with old.binary_peer(port) as s,s.makefile("rb") as q:
            s.sendall(req[:n])
            assert not select.select([s],[],[],.008)[0]
            assert r.mget(K,b"frag-other")==[None,None]
            s.sendall(req[n:]+t.frame(b"MGET",b"frag-other",K,K)+
                      t.frame(b"DEL",K,K,b"frag-other")+t.frame(b"PING"))
            s.shutdown(socket.SHUT_WR)
            assert old.response(q)==("+","OK")
            assert old.response(q)==[b"data",V+b"end",V+b"end"]
            assert old.response(q)==2
            assert old.response(q)==("+","PONG")
    return dict(cuts=list(cuts),prefix_invisible_before_complete=True,del_pipeline_exact=True)

def full_wal(path):
    raw=path.read_bytes()
    assert raw[:8]==b"NZSTATE1"
    at=8
    records=0
    while at+20<=len(raw):
        n=int.from_bytes(raw[at:at+8],"little")
        complement=int.from_bytes(raw[at+8:at+16],"little")
        assert n ^ complement == (1<<64)-1
        if n>len(raw)-at-20:
            break
        body=raw[at+20:at+20+n]
        assert zlib.crc32(body)==int.from_bytes(raw[at+16:at+20],"little")
        at+=20+n
        records+=1
    return dict(records=records,bytes=len(raw),valid_bytes=at,
                sha256=hashlib.sha256(raw).hexdigest(),partial_bytes=len(raw)-at)

def upstream_ack(arm):
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as temp:
        db=Path(temp)
        killed=False
        try:
            with w.server(arm,db,db/"positive.log") as (addr,p,conf,_),old.redis_client(addr[1]) as r:
                assert conf["appendonly"]=="yes" and conf["appendfsync"]=="always"
                assert r.mset({"keep-a":"a","keep-b":"b","drop-a":"a","drop-b":"b"})
                assert r.delete("drop-a","drop-b","drop-a","missing")==2
                p.kill()
                assert p.wait(timeout=5)==-9
                killed=True
        except RuntimeError as e:
            if not killed or str(e)!=f"unexpected {arm} shutdown status -9":
                raise
        with w.server(arm,db,db/"reopen.log") as (addr,_,conf,_),old.redis_client(addr[1]) as r:
            assert conf["appendonly"]=="yes" and conf["appendfsync"]=="always"
            state=r.mget("keep-a","keep-b","drop-a","drop-b")
            assert state==[b"a",b"b",None,None]
        return dict(mode="AOF always",signaled="SIGKILL",read_back=["a","b",None,None],
                    aof_settings=conf)

def negative():
    rows=[]
    for mode in ("memory","sync"):
        with t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as d:
            db=Path(d)
            with t.server("frozen",mode,db) as (port,_),old.redis_client(port) as r:
                assert r.set("left","old",px=120000)
                assert r.set("right","old")
                wal=db/"state.wal"
                initial=full_wal(wal) if mode=="sync" else None
                cli=[]
                for a,c in t.CLI.items():
                    cli.append(dict(client=a,client_elf=t.digest(c),
                         mset=old.cli_error(c,port,["MSET","left","new","right","new"]),
                         del_multi=old.cli_error(c,port,["DEL","left","right"])))
                mset31=old.py_error(lambda:mset(r,*flatten(pairs(31,"old-pair"))),"unknown command")
                del63=old.py_error(lambda:r.delete(*(["left","right"]+["missing"]*61)),"wrong number")
                mset32=protocol_reject(port,t.frame(b"MSET",*flatten(pairs(32,"old-reject"))))
                del64=protocol_reject(port,t.frame(b"DEL",*([b"left"]*64)))
                assert r.mget("left","right")==[b"old",b"old"]
                assert r.pttl("left")>0
                assert initial is None or initial==full_wal(wal)
                rows.append(dict(mode=mode,old_elf=t.digest(t.SERVERS["frozen"]),cli=cli,
                    mset31=mset31,del63=del63,mset32=mset32,del64=del64,state_preserved=True,
                    wal_unchanged=initial is not None))
    return rows

def reference():
    rows=[]
    for arm in ("redis","valkey"):
        with t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as d:
            with t.server(arm,"memory",Path(d)) as (port,_),old.redis_client(port) as r:
                row=dict(arm=arm,server_elf=t.digest(t.SERVERS[arm]),
                    cli=cli_workflows(port,r,arm),redis_py=redis.__version__,semantics=semantics(port,r),
                    size_bounds=bounds(port,r,False),fragmented_commands=fragments(port,r))
        row["ack_reopen"]=upstream_ack(arm)
        rows.append(row)
    return dict(positive=rows,negative_predecessor=negative())

def ack_and_clients(mode):
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as d:
        db=Path(d)
        with t.server("candidate",mode,db) as (port,p),old.redis_client(port) as r:
            row=dict(mode=mode,server_elf=t.digest(t.CAND),cli=cli_workflows(port,r),
                     redis_py=redis.__version__,semantics=semantics(port,r),size_bounds=bounds(port,r,True),
                     fragmented_commands=fragments(port,r))
            if mode=="memory":
                return row
            wal=db/"state.wal"
            initial=full_wal(wal)
            assert r.mset({b"keep-a":b"state\x00",b"keep-b":b"",b"drop-a":b"x",b"drop-b":b"y"})
            inserted=full_wal(wal)
            assert inserted["records"]==initial["records"]+1 and inserted["partial_bytes"]==0
            assert r.delete("drop-a","drop-b","drop-a","missing")==2
            deleted=full_wal(wal)
            assert deleted["records"]==inserted["records"]+1 and deleted["partial_bytes"]==0
            assert r.mget("keep-a","keep-b","drop-a","drop-b")==[b"state\x00",b"",None,None]
            p.kill()
            assert p.wait(timeout=6)==-9
        with t.server("candidate","sync",db) as (port,_),old.redis_client(port) as r:
            assert r.mget("keep-a","keep-b","drop-a","drop-b")==[b"state\x00",b"",None,None]
            assert full_wal(wal)==deleted
        row["ack_reopen"]=dict(signaled="SIGKILL",exact=True,mset_record_delta=1,del_record_delta=1,
                               final_wal=deleted,expected_hex=["737461746500","",None,None])
        return row

def inject(arm,operation,mode):
    with t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as d:
        root=Path(d);db=root/"db";db.mkdir()
        gate,events,release=(root/f for f in ("arm","events","release"))
        env=dict(LD_PRELOAD=str(PROBE),NAZO_ATOMIC_ARM=str(gate),NAZO_ATOMIC_EVENTS=str(events),
                 NAZO_ATOMIC_CASE=mode,NAZO_ATOMIC_RELEASE=str(release))
        if operation=="mset":
            cmd=t.frame(b"MSET",b"a",b"new-a",b"b",b"new-b")
            newer=[b"new-a",b"new-b",None]
        elif operation=="del":
            cmd=t.frame(b"DEL",b"a",b"b",b"a",b"missing")
            newer=[None,None,None]
        else:
            assert operation=="single" and arm=="frozen"
            cmd=t.frame(b"SET",b"a",b"new-a")
            newer=[b"new-a",b"old-b",None]
        before=[b"old-a",b"old-b",None]
        with t.server(arm,"sync",db,env) as (port,p),old.redis_client(port) as r:
            assert r.set(b"a",b"old-a") and r.set(b"b",b"old-b")
            wal=db/"state.wal"
            old_file=full_wal(wal)
            with old.binary_peer(port) as s,s.makefile("rb") as q:
                gate.touch()
                s.sendall(b"\r\n"+cmd+b"\r\n"+t.frame(b"MGET",b"a",b"b")+
                          t.frame(b"SET",b"suffix",b"bad")+t.frame(b"ECHO",b"sentinel"))
                if mode=="hold-sync":
                    limit=time.monotonic()+5
                    while time.monotonic()<limit:
                        if events.exists() and events.read_text()=="at-sync-entry,0,0\n":
                            break
                        time.sleep(.005)
                    else:
                        raise AssertionError("did not reach the pre-sync gate")
                    assert not select.select([s],[],[],.02)[0]
                    response=None
                else:
                    response=old.response(q)
                    assert response==("-","MISCONF storage operation failed"),response
                    assert q.read(1)==b""
                p.kill()
                assert p.wait(timeout=5)==-9
        observed=events.read_text().splitlines()
        killed=full_wal(wal)
        if mode=="enospc-payload":
            assert observed==["wal-header,20,0",f"dev-full-payload,-1,{errno.ENOSPC}"],observed
            assert killed["records"]==old_file["records"] and killed["partial_bytes"]==20
        elif mode=="eio-after-sync":
            assert observed==["sync-real,0,0",f"sync-reported,-1,{errno.EIO}"],observed
            assert killed["records"]==old_file["records"]+1 and killed["partial_bytes"]==0
        else:
            assert observed==["at-sync-entry,0,0"],observed
            assert killed["records"]==old_file["records"]+1 and killed["partial_bytes"]==0
        with t.server(arm,"sync",db) as (port,_),old.redis_client(port) as r:
            values=r.mget("a","b","suffix")
            if mode=="enospc-payload":
                assert values==before and full_wal(wal)==old_file
            elif mode=="eio-after-sync":
                assert values==newer and full_wal(wal)==killed
            else:
                assert values in (before,newer),values
            recovered=full_wal(wal)
        state=[x.hex() if x is not None else None for x in values]
        return dict(arm=arm,operation=operation,fault=mode,signal="SIGKILL",
                    events=observed,reply=response,wal_before=old_file,wal_after_signal=killed,
                    wal_reopen=recovered,reopened_hex=state,suffix_absent=True)

def candidate():
    arm="candidate"
    rows=[ack_and_clients(mode) for mode in ("memory","sync")]
    faults=[inject(arm,op,mode) for op in ("mset","del")
                                  for mode in ("eio-after-sync","enospc-payload","hold-sync")]
    return dict(clients=rows,faults=faults)

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("reference","probe-selftest","candidate"))
    p.add_argument("--candidate",type=Path)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    os.sched_setaffinity(0,{t.CLIENT})
    if a.action=="reference":
        data=reference()
    elif a.action=="probe-selftest":
        data=[inject("frozen","single",mode) for mode in ("eio-after-sync","enospc-payload","hold-sync")]
    else:
        assert a.candidate and a.candidate.is_file()
        t.CAND=a.candidate.resolve()
        t.SERVERS["candidate"]=t.CAND
        data=candidate()
    old.out(a.output,data)

