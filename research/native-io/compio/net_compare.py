"""Network and WAL combinations, qualified before measuring. All arms use the same Rust load generator."""
import itertools
import json
import os
from pathlib import Path
import random
import shutil
import subprocess as sp
import sys
import tempfile

from compare import BASE, COMPIO, HERE, build, digest, durable, env, git, run


def network(tmp, upstream, kind):
    native=build(tmp,upstream,"native")
    one=build(tmp,upstream,"native-one",one=True)
    tree=tmp/"src-native"
    shutil.copyfile(HERE.parent/"probe.rs",tree/"examples/io_probe.rs")
    probe=run.build(tree,tmp/"probe","embedded","fixed-client")
    arms={"native":(native,"native",None),"native-repeat":(native,"native",None),
          "native-one":(one,"native",None)}
    for net in kind.split(","):
        if net not in ("full","driver"): raise ValueError(net)
        binary=build(tmp,upstream,net,net=net,wal=True)
        arms[net]=(binary,"native","auto")
        arms[net+"-file"]=(binary,net,"auto")
        if run.LINUX and net=="full":
            arms[net+"-poll"]=(binary,"native","poll")
        if net=="full":
            arms["full-many"]=(binary,"native","many")
            arms["full-many-file"]=(binary,"full","many")
            arms["full-lazy"]=(binary,"native","lazy")
        if net=="driver":
            arms["driver-hybrid"]=(binary,"native","hybrid")
            arms["driver-ready"]=(binary,"native","ready")
            if run.LINUX:
                arms["driver-ring"]=(binary,"native","uring")
                arms["driver-ring-hybrid"]=(binary,"native","uring-hybrid")
                arms["driver-ring-ready"]=(binary,"native","uring-ready")
    def options(wal, backend):
        return env(NAZO_FILE_IO=wal, NAZO_COMPIO_DRIVER="auto" if backend in ("many","lazy") else backend,
                   NAZO_COMPIO_OWNERS="auto" if backend=="many" else "1",
                   NAZO_COMPIO_TIMER="lazy" if backend in ("lazy","many") else "eager",
                   NAZO_COMPIO_BACKEND="ring" if backend and backend.startswith("uring") else "poll",
                   NAZO_COMPIO_SUBMIT=(backend or "").split("-")[-1] if backend and backend.endswith(("ready","hybrid")) else "payload")
    failures=[]
    active={}
    for name,(binary,wal,backend) in arms.items():
        try:
            with options(wal,backend):
                if name!="native-repeat":
                    run.controls(binary,name,tmp)
                    run.wal_control(binary,name,tmp,"write")
                    run.wal_control(binary,name,tmp,"sync")
                    run.idle_connections(binary,name)
                active[name]=(binary,wal,backend)
        except Exception as exc:
            failures.append(name)
            run.record(version=name,qualification="failed",error=repr(exc))
    if not active: raise RuntimeError("No qualified variants")
    order=list(active)
    rng=random.Random(151)
    for block in range(6):
        if block%2==0: rng.shuffle(order)
        else: order.reverse()
        for name in order:
            binary,wal,backend=active[name]
            with options(wal,backend):
                if not name.endswith("-file"):
                    run.bench(binary,name,probe,block)
                    run.bench(binary,name,probe,block,limit=1)
                for mode,depth in itertools.product(("write","sync"),(1,16)):
                    with tempfile.TemporaryDirectory(dir=tmp) as db:
                        durable(binary,name,Path(db),mode,depth,block)
    if failures: raise RuntimeError(f"Unqualified variants: {failures}")


if __name__=="__main__":
    upstream=Path(sys.argv[2]).resolve()
    assert git(upstream,"rev-parse","HEAD")==COMPIO and not git(upstream,"status","--porcelain","--untracked-files=no")
    run.record(base=BASE,compio=COMPIO,net=sys.argv[1],os=sys.platform,cpus=os.cpu_count())
    with tempfile.TemporaryDirectory() as stage:
        network(Path(stage),upstream,sys.argv[1])
