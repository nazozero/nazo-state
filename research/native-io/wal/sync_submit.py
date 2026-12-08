"""Run the original and two single-submission frame paths through identical ordinary WAL databases."""
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess as sp
import tempfile

REV="9adddd0c39ce608e2e2b90dc70ddbcd242be2580"
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]


def main(tmp):
    tree=tmp/"tree"
    sp.run(["git","clone","-q","--shared","--no-checkout",str(ROOT),str(tree)],check=True)
    sp.run(["git","checkout","-q","--detach",REV],cwd=tree,check=True)
    shutil.copyfile(HERE/"file_panel.rs",tree/"examples/file_panel.rs")
    target=tmp/"target"
    journal=tree/"src/journal.rs"
    original=journal.read_text()
    old="if SYNC {\n        file.write_all(&frame_header(payload))?;\n        file.write_all(payload)\n"
    assert original.count(old)==1
    bins={}
    for name,src in [("split",original),("gather",original.replace(old,"if SYNC {\n        write_pair(file, &frame_header(payload), payload)\n")),
                     ("small",original.replace(old+"    } else if payload.len() <= SMALL_PAYLOAD {","if payload.len() <= SMALL_PAYLOAD {"))]:
        journal.write_text(src)
        sp.run(["cargo","build","--locked","--release","--features","persistence","--example","file_panel","--target-dir",str(target)],cwd=tree,check=True)
        bins[name]=tmp/name
        shutil.copyfile(target/"release/examples/file_panel",bins[name]);bins[name].chmod(0o755)
    bins["repeat"]=bins["split"]
    rng=random.Random(123901); rows={}
    with (ROOT/"wal-submit.jsonl").open("w") as out:
        def record(**r):
            b=json.dumps(r);print(b,file=out,flush=True);print(b,flush=True)
        record(hashes={n:hashlib.sha256(b.read_bytes()).hexdigest() for n,b in bins.items()})
        for block in range(12):
            if block%2==0:
                order=list(itertools.product((24,1024,16384),bins));rng.shuffle(order)
            else:order.reverse()
            for size,arm in order:
                with tempfile.TemporaryDirectory(dir=tmp) as state:
                    row=sp.check_output([bins[arm],Path(state)/"db","ordinary","sync","768",str(size)],text=True,stderr=sp.DEVNULL)
                wall,p99,n,cpu=map(int,row.split())
                rows[block,size,arm]=[wall,p99,cpu]
                record(block=block,size=size,arm=arm,wall=wall,p99=p99,cpu=cpu,n=n)
        for size in (24,1024,16384):
            for arm in ("gather","small","repeat"):
                record(size=size,arm=arm,costs=[statistics.median(rows[b,size,arm][i]/rows[b,size,"split"][i] for b in range(12)) for i in range(3)])


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as t: main(Path(t))
