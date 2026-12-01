"""Replay the same rates and seeds with longer work queues; keep primary observations."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
p=argparse.ArgumentParser()
p.add_argument("--binary",type=Path,required=True)
p.add_argument("--storage",type=Path,required=True)
p.add_argument("--out",type=Path,required=True)
p.add_argument("inputs",nargs="+",type=Path)
a=p.parse_args()
rows=[json.loads(line) for path in a.inputs for line in path.read_text().splitlines()]
with a.out.open("x",buffering=1) as out:
    for r in rows:
        if r["profile"] not in {"one-uniform-80-20","four-uniform-80-20","four-hot-incr","four-sync-incr"}:
            continue
        if r["load"] not in {0.65,1.0,1.6} or r["rep"]>=2:
            continue
        jobs=2097152 if r["mode"]=="memory" else 4096
        with tempfile.TemporaryDirectory(dir=a.storage) as directory:
            cmd=[str(a.binary.resolve()),r["engine"],r["mode"],",".join(map(str,r["cpus"])),
                 str(r["keys"]),str(r["hot_pct"]),str(r["increment_pct"]),str(r["rate"]),
                 str(jobs),str(r["seed"]),directory]
            v=json.loads(subprocess.check_output(cmd,text=True))
        v.update(profile=r["profile"],rep=r["rep"],load=r["load"])
        print(json.dumps(v,separators=(",",":")),file=out)
