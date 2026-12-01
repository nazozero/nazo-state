#!/usr/bin/env python3
"""Reuse the immutable real-CLI process harness from #78."""
import importlib.util
import json
from pathlib import Path
import socket

import redis

ROOT=Path(__file__).resolve().parent
HARNESS=ROOT.parent/"nazo-cli-pipe-20801/official-pipe.py"
spec=importlib.util.spec_from_file_location("cli_pipe",HARNESS)
t=importlib.util.module_from_spec(spec)
spec.loader.exec_module(t)
t.CAND=ROOT/"source/target/release/nazo-state-server"
t.SERVERS["candidate"]=t.CAND

def redis_client(port):
    return redis.Redis(host="127.0.0.1",port=port,protocol=2,socket_timeout=12,
                       socket_connect_timeout=3,decode_responses=False)

def binary_peer(port,buffer=None):
    s=socket.socket()
    s.settimeout(15)
    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    if buffer:
        s.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,buffer)
    s.connect(("127.0.0.1",port))
    return s

def response(r):
    header=r.readline()
    assert header.endswith(b"\r\n"),header
    tag,payload=header[:1],header[1:-2]
    if tag==b"*":
        return [response(r) for _ in range(int(payload))]
    if tag==b"$":
        size=int(payload)
        if size==-1:
            return None
        data=r.read(size+2)
        assert len(data)==size+2 and data[-2:]==b"\r\n"
        return data[:-2]
    if tag==b":":
        return int(payload)
    assert tag in (b"+",b"-"),header
    return (tag.decode(),payload.decode("utf-8",errors="replace"))

def cli_json(cli,port,args):
    import subprocess
    p=subprocess.run([str(cli),"-h","127.0.0.1","-p",str(port),"--json","-2",*args],
                     capture_output=True,timeout=6)
    assert p.returncode==0 and not p.stderr,(args,p.returncode,p.stdout,p.stderr)
    return json.loads(p.stdout)

def cli_error(cli,port,args):
    p=t.client(cli,port,args)
    captured=(p.stdout+p.stderr).decode(errors="replace").strip()
    assert "ERR " in captured,(args,p.returncode,p.stdout,p.stderr)
    return dict(exit=p.returncode,response=captured)

def py_error(fn,fragment=None):
    try:
        fn()
    except redis.ResponseError as e:
        text=str(e)
        if fragment is not None:
            assert fragment.casefold() in text.casefold(),text
        return text
    raise AssertionError("expected command error")

def out(path,value):
    with path.open("x") as f:
        json.dump(value,f,indent=2)
        f.write("\n")

