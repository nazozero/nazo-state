"""Validate the selected product against the incoming main and the frozen historical service."""
import os
from pathlib import Path
import random
import shutil
import subprocess as sp
import sys
import tempfile

from embedded_regression import measure
import run
sys.path.insert(0,str(Path(__file__).with_name("compio")))
from compare import durable, git

OLD="14851df222f968d3a28d2e65f2cdbf646b3de6f4"
START="9adddd0c39ce608e2e2b90dc70ddbcd242be2580"
MAIN="14de192ec8b928d2766b1e342141b2c1334be474"


def experiment(tmp):
    root=run.ROOT
    refs={"start":START,"main":MAIN,"candidate":git(root,"rev-parse","HEAD")}
    if run.LINUX:refs["prior"]=OLD
    tree=tmp/"src"
    sp.run(["git","clone","-q","--shared","--no-checkout",root,tree],check=True)
    programs={}
    for arm,revision in refs.items():
        git(tree,"checkout","-q","--force","--detach",revision)
        shutil.copyfile(root/"research/native-io/probe.rs",tree/"examples/io_probe.rs")
        for kind in ("embedded","server"):
            b=run.build(tree,tmp/"build",kind,arm)
            dest=tmp/(arm+"-"+kind+run.EXE)
            shutil.copy2(b,dest)
            programs[arm,kind]=dest
        run.controls(programs[arm,"server"],arm,tmp)
    programs["repeat","server"]=programs["main","server"]
    programs["repeat","embedded"]=programs["main","embedded"]
    run.record(source_revisions=refs,repeat_is="main",client_revision=START,platform=sys.platform)
    order=list(refs)+["repeat"]
    rng=random.Random(153151)
    for block in range(6):
        if block%2==0:rng.shuffle(order)
        else:order.reverse()
        for arm in order:
            server=programs[arm,"server"]
            run.bench(server,arm,programs["start","embedded"],block)
            run.bench(server,arm,programs["start","embedded"],block,limit=1)
            for mode,n in (("memory",8388608),("write",8192),("sync",1024)):
                with tempfile.TemporaryDirectory(dir=tmp) as folder:
                    row=measure(programs[arm,"embedded"],mode,n,Path(folder)/"state")
                    run.record(version=arm,mode="embedded-"+mode,round=block,**row)
            if arm in ("main","candidate","repeat"):
                for depth in (1,16):
                    with tempfile.TemporaryDirectory(dir=tmp) as folder:
                        durable(server,arm,Path(folder),"sync",depth,block)


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as t:experiment(Path(t))
