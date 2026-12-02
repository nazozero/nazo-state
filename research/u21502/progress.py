"""Bounded native and two-connection service controls; keep injected waits out of normal costs."""
from pathlib import Path
import importlib.util
import hashlib
import json
import os
import platform
import select
import socket
import subprocess
import sys
import tempfile
import time

native, server, shim, source, out = [Path(a).resolve() for a in sys.argv[1:]]
out.mkdir(parents=True,exist_ok=False)
base=source/"crates/nazo-state-server/tests/linux/write_contract.py"
spec=importlib.util.spec_from_file_location("protocol",base)
protocol=importlib.util.module_from_spec(spec); spec.loader.exec_module(protocol)
def env_for(root,checkpoint):
    return dict(os.environ,LD_PRELOAD=str(shim),U21502_CONTROL=str(root),
                U21502_TARGET=str(root/"db"/("checkpoint.tmp" if checkpoint else "state.wal")),
                U21502_CALL="fsync" if checkpoint else "fdatasync")
def record(filename,row):
    with (out / filename).open("a") as handle:
        print(json.dumps(row),file=handle,flush=True)
def control_service(root, checkpoint):
    env=env_for(root,checkpoint)
    with protocol.server(server,[str(root/"db"),"write"],env) as (proc,address):
        with socket.create_connection(address,timeout=5) as owner, socket.create_connection(address,timeout=5) as peer:
            owner_in=owner.makefile("rb"); peer_in=peer.makefile("rb")
            for sock,stream in [(owner,owner_in),(peer,peer_in)]:
                sock.sendall(protocol.frame(b"PING")); assert protocol.reply(stream)==b"+PONG\r\n"
            owner.sendall(protocol.frame(b"SET",b"initial",b"ok")); assert protocol.reply(owner_in)==b"+OK\r\n"
            (root/"armed").touch()
            owner.sendall(protocol.frame(b"NZCHECKPOINT" if checkpoint else b"NZSYNC"))
            since=time.monotonic_ns()
            while not (root/"reached").exists():
                assert time.monotonic_ns()-since<5_000_000_000
                time.sleep(.001)
            peer.sendall(protocol.frame(b"PING")+protocol.frame(b"SET",b"other",b"written"))
            start=time.monotonic_ns()
            ready,_,_=select.select([owner,peer],[],[],.100)
            observed=time.monotonic_ns()-start
            (root/"release").touch()
            owner_reply=protocol.reply(owner_in);ping=protocol.reply(peer_in);put=protocol.reply(peer_in)
            assert (owner_reply,ping,put)==(b"+OK\r\n",b"+PONG\r\n",b"+OK\r\n")
            peer.sendall(protocol.frame(b"NZSYNC")); assert protocol.reply(peer_in)==b"+OK\r\n"
    with protocol.server(server,[str(root/"db"),"write"]) as (_,addr):
        with socket.create_connection(addr,timeout=5) as sock:
            sock.sendall(protocol.frame(b"MGET",b"initial",b"other"))
            assert protocol.reply(sock.makefile("rb"))==[b"ok",b"written"]
    return dict(operation="checkpoint" if checkpoint else "barrier",held_probe_ns=observed,
                owner_readable=owner in ready,peer_readable=peer in ready,after_release=["OK","PONG","OK"],
                explicit_final_sync=True,process_reopen_verified=2)
def main():
    import resource
    info=dict(native_sha256=hashlib.sha256(native.read_bytes()).hexdigest(),service_sha256=hashlib.sha256(server.read_bytes()).hexdigest(),
              gate_sha256=hashlib.sha256(shim.read_bytes()).hexdigest(),kernel=platform.release(),host=platform.node(),
              cpu_affinity=sorted(os.sched_getaffinity(0)),source=subprocess.check_output(["git","-C",source,"rev-parse","HEAD"],text=True).strip(),
              mount=subprocess.check_output(["findmnt","-no","SOURCE,FSTYPE,OPTIONS","-T",out],text=True).strip())
    (out/"local-identity.json").write_text(json.dumps(info,indent=2)+"\n")
    for rep in range(6):
        for mode in (("before","direct") if rep%2==0 else ("direct","before")):
            with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
                start=time.monotonic_ns()
                previous=resource.getrusage(resource.RUSAGE_CHILDREN)
                p=subprocess.run([native,tmp,mode],capture_output=True,text=True,timeout=25)
                after=resource.getrusage(resource.RUSAGE_CHILDREN)
                record("costs.jsonl",dict(rep=rep,mode=mode,exit=p.returncode,stdout=p.stdout,stderr=p.stderr,process_wall_ns=time.monotonic_ns()-start,
                           process_cpu_us=round(1e6*((after.ru_utime-previous.ru_utime)+(after.ru_stime-previous.ru_stime)))))
                p.check_returncode()
    for rep in range(2):
        for mode in ("readwrite","maintenance","checkpoint"):
            with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
                p=subprocess.run([native,tmp,mode],capture_output=True,text=True,timeout=25,env=env_for(Path(tmp),mode=="checkpoint"))
                record("native-controls.jsonl",dict(rep=rep,mode=mode,exit=p.returncode,stdout=p.stdout,stderr=p.stderr))
                p.check_returncode()
        for tick in (False,True):
            with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
                record("service-controls.jsonl",dict(rep=rep,**control_service(Path(tmp),tick)))
main()
