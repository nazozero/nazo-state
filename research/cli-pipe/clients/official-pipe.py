#!/usr/bin/env python3
"""Extend V d02ac927's real CLI test with fixed candidate, empty input and reopen."""
import argparse
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time

ROOT=Path(__file__).resolve().parent
STAGE=ROOT.parent/"nazo-stage83-sync"
CORE=253
CLIENT=254
CAND=ROOT/"source/target/release/nazo-state-server"
BASE=STAGE/"repo/target/release/nazo-state-server"
PROBE=ROOT.parent/"nazo-next-sync/barrier.so"
CLI={name:STAGE/"refs"/(name+"-source")/"src"/(name+"-cli") for name in ("redis","valkey")}
SERVERS={"candidate":CAND,"frozen":BASE,
         **{m:path.with_name(m+"-server") for m,path in CLI.items()}}
BIN_VALUE=b"a\x00b\r\n\xff"
SUMMARY=re.compile(rb"errors:\s*(\d+),\s*replies:\s*(\d+)")

def digest(path):
    return hashlib.file_digest(Path(path).open("rb"),"sha256").hexdigest()

def frame(*args):
    return b"*%d\r\n"%len(args)+b"".join(b"$%d\r\n"%len(x)+x+b"\r\n" for x in args)

def bulk(v):
    return b"$%d\r\n"%len(v)+v+b"\r\n"

@contextmanager
def timing_lock():
    with open("/tmp/nazo-state-round5-timing.lock","a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        yield

def listener(p):
    files=Path(f"/proc/{p.pid}/fd")
    limit=time.monotonic()+8
    while p.poll() is None and time.monotonic()<limit:
        sockets=set()
        for f in files.iterdir():
            try:
                fd=os.readlink(f)
            except FileNotFoundError:
                continue
            if fd.startswith("socket:["):
                sockets.add(fd[8:-1])
        for row in Path("/proc/net/tcp").read_text().splitlines()[1:]:
            fields=row.split()
            if fields[3]=="0A" and fields[9] in sockets:
                return int(fields[1].split(":")[1],16)
        time.sleep(.01)
    raise RuntimeError(f"owned server listener unavailable: exit={p.poll()}")

@contextmanager
def server(arm,mode,db,extra=None):
    binary=SERVERS[arm]
    env=os.environ.copy()
    for name in ("LD_PRELOAD","NAZO80_GATE","NAZO80_LOG","NAZO80_FAIL"):
        env.pop(name,None)
    env.update(extra or {})
    if arm in ("candidate","frozen"):
        cmd=[str(binary),"127.0.0.1:0","16"]+([str(db)] if mode=="sync" else [])
    else:
        with socket.socket() as claim:
            claim.bind(("127.0.0.1",0))
            port=claim.getsockname()[1]
        cmd=[str(binary),"--bind","127.0.0.1","--port",str(port),"--dir",str(db),
             "--save","","--appendonly","no","--io-threads","1","--protected-mode","yes"]
    with tempfile.TemporaryFile() as log:
        process=subprocess.Popen(["taskset","-c",str(CORE),*cmd],stdout=log,stderr=log,env=env)
        try:
            port=listener(process)
            assert digest(Path(f"/proc/{process.pid}/exe"))==digest(binary)
            yield port,process
        except BaseException:
            log.seek(0)
            raw=log.read(3000)
            if raw:
                print(raw.decode(errors="replace"),file=os.sys.stderr,flush=True)
            raise
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                    raise

def client(cli,port,args,stdin=None,timeout=7):
    return subprocess.run([str(cli),"-h","127.0.0.1","-p",str(port),"--raw",*args],
                          input=stdin,capture_output=True,timeout=timeout)

def exact(cli,port,args,want,stdin=None):
    r=client(cli,port,args,stdin)
    assert (r.returncode,r.stdout)==(0,want),(args,r.stdout,r.stderr,r.returncode,want)
    return r

def check_pipe(cli,port,data,replies,success):
    p=client(cli,port,["--pipe","--pipe-timeout","3"],data,timeout=9)
    counts=SUMMARY.search(p.stdout)
    errors,seen=(int(i) for i in counts.groups()) if counts else (None,None)
    ok=p.returncode==0 and errors==0 and seen==replies
    assert ok==success,(p.returncode,p.stdout,p.stderr,replies)
    if not success:
        assert p.returncode!=0 and (errors is None or errors>0),(p.returncode,p.stdout,p.stderr)
    return dict(exit=p.returncode,errors=errors,replies=seen,success=ok,
                stdout=p.stdout.decode(errors="replace"),stderr=p.stderr.decode(errors="replace"))

def check_ttl(cli,port,key):
    out=client(cli,port,["PTTL",key])
    assert out.returncode==0
    pt=int(out.stdout)
    assert 0<pt<=120000,pt
    return pt

def official_matrix():
    rows=[]
    os.sched_setaffinity(0,{CLIENT})
    for name,cli in CLI.items():
        for arm,mode in [
            ("frozen","memory"),("candidate","memory"),("frozen","sync"),("candidate","sync"),
            (name,"memory"),
        ]:
            with timing_lock(), tempfile.TemporaryDirectory(dir=ROOT/"out") as td:
                db=Path(td)
                positive=arm!="frozen"
                with server(arm,mode,db) as (port,_):
                    exact(cli,port,["PING"],b"PONG\n")
                    exact(cli,port,["-x","SET","k"],b"OK\n",BIN_VALUE)
                    exact(cli,port,["GET","k"],BIN_VALUE+b"\n")
                    exact(cli,port,["EXISTS","k","none","k"],b"2\n")
                    wire=frame(b"SET",b"counter",b"7")+frame(b"INCRBY",b"counter",b"5")+frame(b"GET",b"counter")
                    pipe=check_pipe(cli,port,wire,3,positive)
                    exact(cli,port,["GET","counter"],b"12\n")
                    exact(cli,port,["GETDEL","k"],BIN_VALUE+b"\n")
                    exact(cli,port,["EXISTS","k"],b"0\n")
                    empty=check_pipe(cli,port,b"",0,positive)
                    ttl_wire=frame(b"SET",b"binary",BIN_VALUE,b"PX",b"120000")+frame(b"GET",b"binary")
                    ttl_pipe=check_pipe(cli,port,ttl_wire,2,positive)
                    exact(cli,port,["GET","binary"],BIN_VALUE+b"\n")
                    initial_ttl=check_ttl(cli,port,"binary")
                if mode=="sync":
                    with server(arm,mode,db) as (port,_):
                        exact(cli,port,["GET","binary"],BIN_VALUE+b"\n")
                        exact(cli,port,["GET","counter"],b"12\n")
                        exact(cli,port,["EXISTS","k"],b"0\n")
                        reopened=check_ttl(cli,port,"binary")
                        assert reopened<=initial_ttl
                else:
                    reopened=None
                rows.append(dict(client=name,client_version=subprocess.check_output([str(cli),"--version"],text=True).strip(),
                    client_elf_sha256=digest(cli),server=arm,server_elf_sha256=digest(SERVERS[arm]),
                    mode=mode,three_commands=pipe,empty=empty,binary_ttl=ttl_pipe,counter=12,
                    payload_hex=BIN_VALUE.hex(),initial_pttl_ms=initial_ttl,reopen_pttl_ms=reopened,
                    ordinary_get_set_getdel_exists=True))
                print(name,arm,mode,"pipe",pipe["exit"],pipe["errors"],pipe["replies"],flush=True,file=os.sys.stderr)
    return rows

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output",required=True,type=Path)
    a=p.parse_args()
    with a.output.open("x") as out:
        json.dump(official_matrix(),out,indent=2)
        out.write("\n")

