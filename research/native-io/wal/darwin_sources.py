"""File-level Darwin ablations on ordinary TTL and untimed writes."""
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess as sp
import tempfile

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
BASE="14851df222f968d3a28d2e65f2cdbf646b3de6f4"
HEAD="9adddd0c39ce608e2e2b90dc70ddbcd242be2580"


def main(tmp):
    tree=tmp/"tree"
    sp.run(["git","clone","-q","--shared","--no-checkout",str(ROOT),str(tree)],check=True)
    binaries={}
    hashes={}
    for arm in ("base","current","old-journal","old-durable","stamp"):
        rev=BASE if arm=="base" else HEAD
        sp.run(["git","checkout","-q","-f","--detach",rev],cwd=tree,check=True)
        if arm in ("old-journal","old-durable"):
            files=["src/journal.rs"] if arm=="old-journal" else ["src/durable.rs","src/durable/recovery.rs"]
            sp.run(["git","restore","--source",BASE,"--",*files],cwd=tree,check=True)
        if arm=="stamp":
            p=tree/"src/durable.rs"; text=p.read_text()
            start=text.index("enum Operation<K, V, S = WireStamp>")
            end=text.index("impl Operation<",start)
            decl=text[start:end]
            text=text[:start]+decl.replace(", S = WireStamp","").replace("Option<S>","Option<WireStamp>").replace("expires_at: S,","expires_at: WireStamp,")+text[end:]
            p.write_text(text)
        shutil.copyfile(HERE/"file_panel.rs",tree/"examples/wal_source.rs")
        target=tmp/"target"
        if target.exists():shutil.rmtree(target)
        sp.run(["cargo","build","--locked","--release","--target-dir",target,"--features","persistence","--example","wal_source"],cwd=tree,check=True)
        b=tmp/arm;shutil.copy2(target/"release/examples/wal_source",b)
        hashes[arm]=hashlib.sha256(b.read_bytes()).hexdigest()
        binaries[arm]=b
    binaries["repeat"]=binaries["current"]
    with (ROOT/"source-writes.jsonl").open("w") as out:
        def record(**kw):
            s=json.dumps(kw); print(s,file=out,flush=True); print(s,flush=True)
        record(hashes=hashes)
        rng=random.Random(14605);rows={}
        for block in range(12):
            if block%2==0:
                order=[(m,a) for m in ("api","ttl") for a in binaries];rng.shuffle(order)
            else:order.reverse()
            for mode,arm in order:
                with tempfile.TemporaryDirectory(dir=tmp) as p:
                    row=sp.check_output([binaries[arm],Path(p)/"db",mode,"write","32768","1024"],stderr=sp.DEVNULL,text=True)
                wall,p99,n,cpu=map(int,row.split())
                record(block=block,mode=mode,arm=arm,wall=wall,p99=p99,cpu=cpu,n=n)
                rows[block,mode,arm]=[wall,p99,cpu]
        for mode in ("api","ttl"):
            for arm in binaries:
                record(mode=mode,arm=arm,costs_vs_current=[statistics.median(rows[b,mode,arm][i]/rows[b,mode,"current"][i] for b in range(12)) for i in range(3)])


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp: main(Path(tmp))
