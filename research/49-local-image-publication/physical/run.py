"""Crash, reopen, issue fresh transactions and crash the same directory again."""
import argparse
import csv
import itertools
import os
from pathlib import Path
import signal
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("binary", type=Path)
p.add_argument("work", type=Path)
p.add_argument("receipt", type=Path)
a = p.parse_args()
a.binary = a.binary.resolve()
a.work.mkdir(exist_ok=True, parents=True)
def call(db, mode, *args, env=None):
    return subprocess.run([a.binary, db, mode, *map(str,args)], capture_output=True, text=True,
                          env=env, timeout=25)
def state(db):
    r = call(db, "check")
    r.check_returncode()
    values = {int(i):int(g) for _,i,g in (s.split() for s in r.stdout.splitlines())}
    assert len(values) == 12
    return values
with tempfile.TemporaryDirectory() as temp, a.receipt.open("w", newline="") as out:
    shim = Path(temp) / "cut.so"
    subprocess.run(["cc","-O2","-Wall","-Werror","-fPIC","-shared",Path(__file__).with_name("cuts.c"),"-o",shim],check=True)
    writer = csv.writer(out)
    writer.writerow("case generation operation occurrence side mode exit witness acks previous reopened file_bytes stage_bytes health".split())
    cuts = [("stage-write",1),("stage-write",3),("stage-write",4),("stage-write",5),
            ("stage-sync",1),("rename",1),("dir-sync",1)]
    def inject(db, ci, g, cut, previous):
        (name,n),side,mode = cut
        env = dict(os.environ, LD_PRELOAD=str(shim), CUT_OP=name, CUT_N=str(n), CUT_SIDE=side, CUT_MODE=mode)
        r = call(db, "run", g, env=env)
        assert r.stderr.count("cut reached") == 1, (cut,r.stdout,r.stderr)
        assert r.returncode == (-signal.SIGKILL if mode=="kill" else 0), (cut,r)
        assert "gate four-acks" in r.stdout
        if mode=="eio": assert "checkpoint error" in r.stdout
        acks = {int(s.split()[1]) for s in r.stdout.splitlines() if s.startswith("ack ")}
        assert len(acks)>=4
        recovered = state(db)
        assert all(value in {previous[i],g} and (i not in acks or value==g)
                   for i,value in recovered.items()), (cut,previous,acks,recovered)
        vec = lambda values: "/".join(map(str,values))
        writer.writerow([ci,g,name,n,side,mode,r.returncode,1,vec(sorted(acks)),vec(previous.values()),
                         vec(recovered.values()),(db/"state.wal").stat().st_size,
                         (db/"checkpoint.tmp").stat().st_size if (db/"checkpoint.tmp").exists() else 0,
                         next((s.split()[1] for s in r.stdout.splitlines() if s.startswith("health ")), "")])
        out.flush()
        return recovered
    stages = list(itertools.product(cuts,["before","after"],["kill","eio"]))
    for ci, first in enumerate(stages):
        with tempfile.TemporaryDirectory(dir=a.work) as root:
            db = Path(root)/"db"
            call(db,"init").check_returncode()
            v = inject(db,ci,2,first,state(db))
            second = stages[(ci+15)%len(stages)]
            inject(db,ci,3,second,v)
print(f"passed {len(stages)*2} injected publications through separate process reopen")
