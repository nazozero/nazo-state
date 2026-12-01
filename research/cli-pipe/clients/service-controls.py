#!/usr/bin/env python3
"""Run targeted framing, interleaving, unaffected command semantics, and durable EIO controls."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import select
import socket
import tempfile
import time

Q=Path(__file__).resolve().parent
m=importlib.util.spec_from_file_location("official_pipe",Q/"official-pipe.py")
t=importlib.util.module_from_spec(m)
m.loader.exec_module(t)

def peer(port,timeout=13):
    s=socket.create_connection(("127.0.0.1",port),timeout)
    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    return s

def reply(r):
    line=r.readline()
    if not line or not line.endswith(b"\r\n"):
        raise AssertionError(("missing RESP reply",line))
    prefix, data=line[:1],line[1:-2]
    if prefix==b"$":
        n=int(data)
        if n==-1:
            return ["nil",None]
        out=r.read(n+2)
        assert len(out)==n+2 and out.endswith(b"\r\n")
        return ["bulk",out[:-2].hex()]
    if prefix==b":":
        return ["integer",int(data)]
    assert prefix in (b"+",b"-"),line
    return ["ok" if prefix==b"+" else "error",data.decode(errors="replace")]

def call(port,*cmd):
    with peer(port) as s,s.makefile("rb") as r:
        s.sendall(t.frame(*cmd))
        return reply(r)

def empty_or_fin(s,delay=.05):
    events,_,_=select.select([s],[],[],delay)
    return events

def framing(mode):
    with t.timing_lock(), tempfile.TemporaryDirectory(dir=Q/"out") as td:
        db=Path(td)
        with t.server("candidate",mode,db) as (port,_):
            records=[]
            data=b"A\r\nB\x00\xffC"
            wire=b"\r\n"+t.frame(b"ECHO",data)
            cuts={
                "in_crlf":1,"after_crlf":2,"array_marker":3,"in_array_header_crlf":5,
                "bulk_marker":7,"in_bulk_header_crlf":9,"in_body_crlf":len(wire)-len(data),
                "in_final_terminator":len(wire)-1,
            }
            for name,cut in cuts.items():
                assert 0<cut<len(wire)
                with peer(port) as c,c.makefile("rb") as r:
                    c.sendall(wire[:cut])
                    assert not empty_or_fin(c),name
                    if name=="in_crlf":
                        assert call(port,b"PING")==["ok","PONG"]
                    c.sendall(wire[cut:])
                    assert reply(r)==["bulk",data.hex()]
                    assert not empty_or_fin(c,.01)
                records.append(dict(cut=name,byte_offset=cut,one_reply=True))
            rejected=[]
            for bad in (b"\rX",b"\n",b"*1\r\n\r\n",b"*1\r\n$1\r\nX!!"):
                with peer(port) as c,c.makefile("rb") as r:
                    c.sendall(bad+t.frame(b"SET",b"bad-suffix",b"bad"))
                    result=reply(r)
                    assert result[0]=="error" and result[1].startswith("ERR Protocol error:"),result
                    assert r.read(1)==b""
                rejected.append(dict(wire_hex=bad.hex(),reply=result,eof=True))
            assert call(port,b"GET",b"bad-suffix")==["nil",None]

            # One short write crosses the internal 64-frame turn budget without
            # requiring an additional client write. A longer one crosses reads.
            budget=[]
            for n in (4097,32769):
                with peer(port) as c,c.makefile("rb") as r:
                    start=time.monotonic()
                    c.sendall(b"\r\n"*n+t.frame(b"ECHO",data))
                    assert call(port,b"PING")==["ok","PONG"]
                    assert reply(r)==["bulk",data.hex()]
                    assert not empty_or_fin(c,.01)
                    budget.append(dict(blank_lines=n,answered_peers=2,client_wall_ms=round((time.monotonic()-start)*1000,3)))
            halfclose=[]
            for tail in (b"\r\n"+t.frame(b"GET",b"fin"),b"\r"):
                with peer(port) as c,c.makefile("rb") as r:
                    c.sendall(t.frame(b"SET",b"fin",data)+tail)
                    c.shutdown(socket.SHUT_WR)
                    assert reply(r)==["ok","OK"]
                    if len(tail)>1:
                        assert reply(r)==["bulk",data.hex()]
                    assert r.read(1)==b""
                    halfclose.append(dict(tail="complete" if len(tail)>1 else "partial_cr",
                                          expected_prefix_and_fin=True))

            with peer(port) as c:
                start=time.monotonic()
                c.sendall(b"\r")
                assert not empty_or_fin(c,.15)
                assert call(port,b"PING")==["ok","PONG"]
                assert empty_or_fin(c,12)
                assert c.recv(1)==b""
                close_ms=round((time.monotonic()-start)*1000,3)
            assert 9500<=close_ms<=12200,close_ms
            assert call(port,b"PING")==["ok","PONG"]
        if mode=="sync":
            with t.server("candidate",mode,db) as (port,_):
                assert call(port,b"GET",b"fin")==["bulk",data.hex()]
                assert call(port,b"GET",b"bad-suffix")==["nil",None]
        return dict(mode=mode,elf_sha256=t.digest(t.CAND),split=records,rejected=rejected,budget=budget,
                    halfclose=halfclose,slow_partial_cr_eof_ms=close_ms,
                    healthy_peer_live_during_and_after=True,sync_reopen=mode=="sync")

CASE=[
    ("set_repeat_px",("SET","absent","new","PX","60000","PX","120000")),
    ("getex_repeat_px",("GETEX","live","PX","60000","PX","120000")),
    ("getex_repeat_persist",("GETEX","live","PERSIST","PERSIST")),
    ("getex_missing_repeat_persist",("GETEX","absent","PERSIST","PERSIST")),
    ("getex_missing_bad_option",("GETEX","absent","WRONG")),
    ("getex_missing_bad_px",("GETEX","absent","PX","no")),
    ("getex_missing_px_without_value",("GETEX","absent","PX")),
    ("getex_present_bad_px",("GETEX","live","PX","no")),
]
def ttl_label(x):
    assert x[0]=="integer"
    if x[1]<0:
        return {-2:"missing",-1:"no expiry"}[x[1]]
    return "expiry" if x[1]>0 else "at expiry"

def semantics():
    results=[]
    os.sched_setaffinity(0,{t.CLIENT})
    for mode in ("memory","sync"):
        arms=("frozen","candidate","redis","valkey") if mode=="memory" else ("frozen","candidate")
        for arm in arms:
            with t.timing_lock(), tempfile.TemporaryDirectory(dir=Q/"out") as td:
                with t.server(arm,mode,Path(td)) as (port,_):
                    cases=[]
                    for label,cmd in CASE:
                        assert call(port,b"SET",b"live",b"old",b"PX",b"90000")==["ok","OK"]
                        assert call(port,b"DEL",b"absent")[0]=="integer"
                        r=call(port,*(item.encode() for item in cmd))
                        cases.append(dict(case=label,argv=cmd,reply=r,live=call(port,b"GET",b"live"),
                                          live_ttl=ttl_label(call(port,b"PTTL",b"live")),
                                          missing=call(port,b"GET",b"absent"),
                                          missing_ttl=ttl_label(call(port,b"PTTL",b"absent"))))
                    results.append(dict(arm=arm,mode=mode,elf_sha256=t.digest(t.SERVERS[arm]),cases=cases))
    for mode in ("memory","sync"):
        a={x["arm"]:x["cases"] for x in results if x["mode"]==mode}
        assert a["frozen"]==a["candidate"],(mode,a)
    return results

def durable_fail():
    records=[]
    os.sched_setaffinity(0,{t.CLIENT})
    for a,b,expect in [(t.frame(b"INCR",b"x"),t.frame(b"INCR",b"x"),[(b"x",["bulk",b"1".hex()])]),
                      (t.frame(b"SET",b"first",b"yes"),t.frame(b"SET",b"suffix",b"no"),
                       [(b"first",["bulk",b"yes".hex()]),(b"suffix",["nil",None])])]:
        with t.timing_lock(), tempfile.TemporaryDirectory(dir=Q/"out") as td:
            root=Path(td)
            db=root/"db"
            db.mkdir()
            gate,log=root/"gate",root/"sync.log"
            env=dict(LD_PRELOAD=str(t.PROBE),NAZO80_GATE=str(gate),NAZO80_LOG=str(log),NAZO80_FAIL="1")
            wire=b"\r\n"+a+b"\r\n"+b+b"\r\n"+t.frame(b"ECHO",b"sentinel")
            with t.server("candidate","sync",db,env) as (port,proc):
                with peer(port) as c,c.makefile("rb") as r:
                    gate.touch()
                    c.sendall(wire)
                    got=reply(r)
                    assert got==["error","MISCONF storage operation failed"],got
                    assert r.read(1)==b""
                    proc.kill()
                    assert proc.wait(timeout=5)==-9
            spans=[list(map(int,line.split(","))) for line in log.read_text().splitlines()]
            assert len(spans)==1 and spans[0][3:]==[0,-1],spans
            raw=(db/"state.wal").read_bytes()
            assert raw[:8]==b"NZSTATE1" and len(raw)==28+int.from_bytes(raw[8:16],"little")
            with t.server("candidate","sync",db) as (port,_):
                observed={k.decode():call(port,b"GET",k) for k,_ in expect}
                assert observed=={k.decode():v for k,v in expect}
            records.append(dict(sent_hex=wire.hex(),response=got,eof=True,real_sync_count=len(spans),
                                actual_sync_rc=0,reported_sync_rc=-1,wal_records=1,
                                wal_sha256=t.digest(db/"state.wal"),reopened=observed,
                                candidate_elf_sha256=t.digest(t.CAND)))
    return records

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("panel",choices=("framing","semantics","durable-failure"))
    p.add_argument("--output",required=True,type=Path)
    a=p.parse_args()
    os.sched_setaffinity(0,{t.CLIENT})
    with a.output.open("x") as out:
        outputs={"framing":lambda:[framing(mode) for mode in ("memory","sync")],
                 "semantics":semantics,"durable-failure":durable_fail}
        json.dump(outputs[a.panel](),out,indent=2)
        out.write("\n")

