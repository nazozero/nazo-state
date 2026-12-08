"""Build the two frozen production variants and verify each measured WAL after process termination."""
import itertools
import os
from pathlib import Path
import random
import shutil
import subprocess as sp
import sys
import tempfile

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"compio"))
from compare import BASE,digest,durable,git,run


def main(tmp):
    candidate=git(run.ROOT,"rev-parse","HEAD")
    tree=tmp/"tree"
    sp.run(["git","clone","-q","--shared","--no-checkout",str(run.ROOT),str(tree)],check=True)
    paths={}
    for arm,rev in (("split",BASE),("gather",candidate)):
        git(tree,"checkout","-q","-f","--detach",rev)
        # Same source directory and build flags across revisions.
        raw=run.build(tree,tmp/"build","server",arm)
        paths[arm]=tmp/arm
        shutil.copy2(raw,paths[arm])
    paths["repeat"]=paths["split"]
    run.record(source=candidate,hashes={a:digest(p) for a,p in paths.items()})
    for arm in ("split","gather"):
        for mode in ("sync","write"):
            run.wal_control(paths[arm],arm,tmp,mode)
    rng=random.Random(151400)
    for block in range(8):
        if block%2==0:
            order=list(itertools.product(paths,(1,16),("write","sync")));rng.shuffle(order)
        else: order.reverse()
        for arm,depth,mode in order:
            with tempfile.TemporaryDirectory(dir=tmp) as root: durable(paths[arm],arm,Path(root),mode,depth,block)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as base: main(Path(base))
