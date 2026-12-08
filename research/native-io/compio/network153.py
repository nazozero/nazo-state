"""Qualify a #153 transport through original production TCP, session, recovery and timeout paths."""
import os
from pathlib import Path
import random
import shutil
import subprocess as sp
import sys
import tempfile
import time

import compare as c
from compare import run
from full153.session_control import checks

MAIN=os.environ.get("NAZO_NET_BASE","438ce30df0bc21c97ef13f4be264105cf7bdd121")

def settings(kind, owners, submit, backend, wal):
    return c.env(NAZO_COMPIO_OWNERS=owners, NAZO_COMPIO_TIMER="lazy", NAZO_COMPIO_DRIVER="auto",
                 NAZO_COMPIO_BACKEND=backend, NAZO_COMPIO_SUBMIT=submit, NAZO_FILE_IO=wal,
                 NAZO_REPLAY_IO=wal if wal in ("full","driver") else "stock")

def push_panel(binary,arm,block):
    # Completion requires the publish reply and every byte of delivery on a different connection.
    chan=b"v\x00x"
    with run.launch(binary,arm) as (port,proc),run.connect(port) as subscriber,run.connect(port) as pub:
        subscriber.sendall(run.frame(b"SELECT",b"173")+run.frame(b"SUBSCRIBE",chan))
        run.expect(subscriber,b"+OK\r\n*3\r\n$9\r\nsubscribe\r\n$3\r\n"+chan+b"\r\n:1\r\n")
        for depth in (1,16):
            cells=[bytes([n])*24 for n in range(64)]
            packets=[b"".join(run.frame(b"PUBLISH",chan,cells[(j+i)%64]) for i in range(depth)) for j in range(64)]
            replies=[b"".join(b"*3\r\n$7\r\nmessage\r\n$3\r\n"+chan+b"\r\n$24\r\n"+cells[(j+i)%64]+b"\r\n" for i in range(depth)) for j in range(64)]
            ack=b":1\r\n"*depth
            rounds=2048
            samples=[]
            cpu=run.cpu_seconds(proc);start=time.perf_counter_ns()
            for n in range(rounds):
                t=time.perf_counter_ns();pub.sendall(packets[n%64]);run.expect(pub,ack)
                run.expect(subscriber,replies[n%64]);samples.append(time.perf_counter_ns()-t)
            wall=time.perf_counter_ns()-start
            run.record(version=arm,round=block,mode="cross-db-push",depth=depth,count=rounds*depth,
                       wall_ns=wall,p99_ns=sorted(samples)[(rounds*99+99)//100-1],
                       rss_after_bytes=proc.memory_info().rss,**run.cpu_result(run.cpu_seconds(proc)-cpu,rounds*depth))

def main(tmp,up,kind):
    c.BASE=MAIN
    assert c.git(up,"rev-parse","HEAD")==c.COMPIO
    production=c.build(tmp,up,"native")
    tree=tmp/"src-native"
    shutil.copyfile(c.HERE.parent/"probe.rs",tree/"examples/io_probe.rs")
    probe=run.build(tree,tmp/"client","embedded","client")
    variants={"native":(production,"auto","payload","poll"),"native-repeat":(production,"auto","payload","poll")}
    if kind=="full153":
        variants["native-one"]=(c.build(tmp,up,"native-one",one=True),"1","payload","poll")
    candidate=c.build(tmp,up,kind,net=kind,wal=True,replay=True)
    if kind=="driver153":
        with settings(kind,"auto","payload","poll","native"):
            sp.run([sys.executable,str(c.HERE/"driver153/push_partial.py"),str(run.ROOT),str(candidate)],check=True)
        run.record(fragmented_push_offsets=24,checked_policies=["ready","payload","hybrid"])
    if kind=="full153":
        variants.update({"full-many":(candidate,"auto","payload","poll"),"full-one":(candidate,"1","payload","poll")})
    else:
        variants.update({"driver":(candidate,"auto","payload","poll"),"hybrid":(candidate,"auto","hybrid","poll")})
        if run.LINUX:
            variants["driver-ring"]=(candidate,"auto","payload","ring")
            variants["hybrid-ring"]=(candidate,"auto","hybrid","ring")
    run.record(main=MAIN,compio=c.COMPIO,kind=kind)
    active={};failures=[]
    for arm,(bin,owners,submit,backend) in variants.items():
        try:
            with settings(kind,owners,submit,backend,"native"):
                if bin==candidate:
                    # Cargo always runs this checkout's server. The tests create actual sockets and databases.
                    sp.run(["cargo","test","--release","--target-dir",str(tmp/"build"),"-p","nazo-state-server",
                            "--test","tcp","--","--test-threads=1"],cwd=tmp/("src-"+kind),check=True)
                    run.record(version=arm,official_tcp_tests=True)
                if arm!="native-repeat":
                    run.controls(bin,arm,tmp);run.wal_control(bin,arm,tmp,"sync");run.idle_connections(bin,arm)
                    if bin==candidate or arm=="native":checks(bin,arm)
            active[arm]=variants[arm]
        except Exception as e:
            run.record(version=arm,qualification="failed",error=repr(e));failures.append(arm)
    order=list(active);rng=random.Random(153244)
    wal="full" if kind=="full153" else "driver"
    for block in range(6):
        if block%2==0:rng.shuffle(order)
        else:order.reverse()
        for arm in order:
            bin,owners,submit,backend=active[arm]
            with settings(kind,owners,submit,backend,"native"):
                run.bench(bin,arm,probe,block)
                run.bench(bin,arm,probe,block,limit=1)
                push_panel(bin,arm,block)
            modes=["native",wal] if arm in ("full-many","driver","hybrid") else ["native"]
            for path in modes:
                with settings(kind,owners,submit,backend,path):
                    name=arm if path=="native" else arm+"-file"
                    for mode in ("write","sync"):
                        with tempfile.TemporaryDirectory(dir=tmp) as dest:
                            c.durable(bin,name,Path(dest),mode,16,block)
    if failures:raise RuntimeError(f"rejected transports {failures}")

if __name__=="__main__":
    assert sys.argv[2] in ("full153","driver153")
    with tempfile.TemporaryDirectory() as d: main(Path(d),Path(sys.argv[1]).resolve(),sys.argv[2])
