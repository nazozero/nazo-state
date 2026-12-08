"""Compare actual RESP services on the same native host, with frozen sources and durable ACK verification."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess as sp
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import run

BASE = "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"
COMPIO = "9be8021cc66f75e1a346a0c6e839cb588310dc5c"


def git(cwd, *cmd):
    return sp.check_output(["git", *cmd],cwd=cwd,text=True).strip()


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build(tmp, upstream, name, *, net=None, wal=False, one=False, replay=False):
    tree = tmp / ("src-" + name)
    sp.run(["git", "clone", "-q", "--shared", "--no-checkout", str(run.ROOT), str(tree)], check=True)
    git(tree, "checkout", "-q", "--detach", BASE)
    if net:
        sp.run([sys.executable, str(HERE / net / "apply.py"), str(tree), str(upstream)], check=True)
    if wal:
        sp.run([sys.executable, str(HERE / "file/apply.py"), str(tree), str(upstream)], check=True)
    if replay:
        sp.run([sys.executable, str(HERE / ("recovery/current/apply.py" if "length.clamp(1, 32 * 1024)" in (tree/"src/journal.rs").read_text() else "recovery/apply.py")), str(tree), str(upstream)], check=True)
    if one:
        p=tree/"crates/nazo-state-server/src/admission.rs"
        src=p.read_text()
        key="if count == 1 {"
        assert src.count(key)==1
        p.write_text(src.replace(key, "if count > 0 {"))
    target=tmp/"build"
    args=["cargo","build","--release","--target-dir",str(target),"-p","nazo-state-server"]
    if (not net) and (not wal):
        args.append("--locked")
    sp.run(args,cwd=tree,check=True)
    binary=tmp/(name + run.EXE)
    shutil.copy2(target/("release/nazo-state-server" + run.EXE),binary)
    lock=run.OUT/(name+"-Cargo.lock");shutil.copyfile(tree/"Cargo.lock",lock)
    deps=sp.check_output(["cargo","tree","-p","nazo-state-server","-e","normal"],cwd=tree,text=True)
    (run.OUT/(name+"-tree.txt")).write_text(deps)
    run.record(build=name,sha256=digest(binary),lock=digest(lock),bytes=binary.stat().st_size)
    return binary


@contextmanager
def env(**changes):
    old={key:os.environ.get(key) for key in changes}
    try:
        for key,value in changes.items():
            if value is None: os.environ.pop(key,None)
            else: os.environ[key]=value
        yield
    finally:
        for key,value in old.items():
            if value is None: os.environ.pop(key,None)
            else: os.environ[key]=value


def durable(binary, arm, temp, mode, depth, block, *, groups=None):
    # Every SET changes a value, including across passes. Kill immediately after
    # the last ACK and check the complete final key space on a new process.
    path=temp/"state"
    if groups is None:
        groups=160 if depth==16 else 768
    values=[bytes([v])*1024 for v in range(4)]
    keys=[i.to_bytes(4,"little") for i in range(32)]
    packets=[[run.frame(b"SET",key,value) for key in keys] for value in values]
    groups_wire=[b"".join(packets[(i//32)%4][i%32] for i in range(g*depth,(g+1)*depth))
                 for g in range(128//depth)]
    expected=b"+OK\r\n"*depth
    with run.launch(binary,arm,mode,path) as (port,proc), run.connect(port) as sock:
        lat=[]; cpu=run.cpu_seconds(proc)
        start=time.perf_counter_ns()
        for g in range(groups):
            one=time.perf_counter_ns()
            sock.sendall(groups_wire[g%len(groups_wire)])
            run.expect(sock,expected)
            lat.append(time.perf_counter_ns()-one)
        wall=time.perf_counter_ns()-start
        cpu=run.cpu_seconds(proc)-cpu
        rss=proc.memory_info().rss
        threads=proc.num_threads()
    count=groups*depth
    with run.launch(binary,arm,mode,path) as (port,_),run.connect(port) as sock:
        sock.sendall(b"".join(run.frame(b"GET",k) for k in keys))
        reply=b"".join(b"$1024\r\n"+values[((count-1-(count-1-i)%32)//32)%4]+b"\r\n" for i in range(32))
        run.expect(sock,reply)
    lat.sort()
    run.record(version=arm,mode="durable-"+mode,round=block,depth=depth,count=count,samples=groups,
               p99_ns=lat[(99*groups+99)//100-1],wall_ns=wall,rss_after_bytes=rss,
               threads=threads,verified_keys=32,**run.cpu_result(cpu,count))


def compare(tmp, upstream, panel):
    binaries={"native": build(tmp,upstream,"native")}
    cfg={"native":("native","native"),"repeat":("native","native")}
    if panel=="file":
        binaries["wal"]=build(tmp,upstream,"wal",wal=True)
        for f in ("native","owner-native","full","driver"):
            cfg["wal-"+f]=("wal",f)
    else:
        raise ValueError(panel)
    active={}
    failures=[]
    for name,(base,file) in cfg.items():
        try:
            with env(NAZO_FILE_IO=file):
                if name!="repeat":
                    run.wal_control(binaries[base],name,tmp,"write")
                    run.wal_control(binaries[base],name,tmp,"sync")
                active[name]=(base,file)
        except Exception as exc:
            failures.append(name)
            run.record(version=name,qualification="failed",error=repr(exc))
    order=list(active)
    rng=random.Random(151009)
    for block in range(6):
        if block%2==0: rng.shuffle(order)
        else: order.reverse()
        for name in order:
            base,file=active[name]
            with env(NAZO_FILE_IO=file):
                for mode in ("write","sync"):
                    for depth in (1,16):
                        with tempfile.TemporaryDirectory(dir=tmp) as state:
                            durable(binaries[base],name,Path(state),mode,depth,block)
    if failures:
        raise RuntimeError(f"Qualification failures: {failures}")


if __name__=="__main__":
    panel=sys.argv[1]
    upstream=Path(sys.argv[2]).resolve()
    if git(upstream,"rev-parse","HEAD")!=COMPIO or git(upstream,"status","--porcelain","--untracked-files=no"):
        raise SystemExit("Compio identity mismatch")
    run.record(base=BASE,compio=COMPIO,panel=panel,host=platform.platform(),cpu=os.cpu_count())
    with tempfile.TemporaryDirectory() as tmp:
        compare(Path(tmp),upstream,panel)
