#!/usr/bin/env python3
"""Observe legacy durable Delete records for expired/missing keys without claiming residency."""
import argparse
import importlib.util
import os
from pathlib import Path
import tempfile
import time

Q=Path(__file__).resolve().parent
m=importlib.util.spec_from_file_location("atomic_check",Q/"atomic-check.py")
c=importlib.util.module_from_spec(m)
m.loader.exec_module(c)

def varint(buf,at):
    value=0
    shift=0
    for _ in range(10):
        b=buf[at]
        at+=1
        value|=(b&127)<<shift
        if not b&128:
            return value,at
        shift+=7
    raise AssertionError("invalid Postcard varint")

def decode_delete_frame(raw,at):
    length=int.from_bytes(raw[at:at+8],"little")
    part=raw[at+20:at+20+length]
    n,pos=varint(part,0)
    keys=[]
    for _ in range(n):
        tag,pos=varint(part,pos)
        assert tag==1,"expected only existing Delete wire variants"
        length,pos=varint(part,pos)
        keys.append(part[pos:pos+length].decode())
        pos+=length
    assert pos==len(part)
    return keys,at+20+len(part)

def observe(arm,multi):
    with c.t.timing_lock(),tempfile.TemporaryDirectory(dir=Q/"out") as x:
        db=Path(x)
        with c.t.server(arm,"sync",db) as (port,_),c.old.redis_client(port) as r:
            wal=db/"state.wal"
            assert r.set("expired","value",px=3)
            time.sleep(.012)
            before=c.full_wal(wal)
            assert r.pttl("expired")==-2 and r.pttl("unknown")==-2
            if multi:
                result=r.delete("expired","unknown","expired")
                counts=[result]
            else:
                counts=[r.delete("expired"),r.delete("unknown")]
            assert not any(counts),counts
            after=c.full_wal(wal)
            assert after["partial_bytes"]==0
            at=before["valid_bytes"]
            raw=wal.read_bytes()
            appended=[]
            while at<len(raw):
                keys,at=decode_delete_frame(raw,at)
                appended.append(keys)
            assert at==len(raw)
            assert r.mget("expired","unknown")==[None,None]
        with c.t.server(arm,"sync",db) as (port,_),c.old.redis_client(port) as r:
            assert r.mget("expired","unknown")==[None,None]
        if arm=="frozen" or not multi:
            assert appended==[["expired"],["unknown"]],appended
        return dict(arm=arm,multi=multi,reply_counts=counts,appended_delete_keys=appended,wal_before=before,
                    wal_after=after,reopened=[None,None],expired_residency="unobservable through wire")

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--candidate",type=Path)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    os.sched_setaffinity(0,{c.t.CLIENT})
    if a.candidate:
        c.t.CAND=a.candidate.resolve()
        c.t.SERVERS["candidate"]=c.t.CAND
        result=[observe("candidate",False),observe("candidate",True)]
    else:
        result=[observe("frozen",False)]
    c.old.out(a.output,result)

