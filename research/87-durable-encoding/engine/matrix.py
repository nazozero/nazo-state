"""Run in an ext4/XFS work directory; never write a database in the checkout."""
import argparse
import csv
import hashlib
import os
import subprocess
import tempfile
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("work", type=Path)
ap.add_argument("output", type=Path)
ap.add_argument("--rounds", type=int, default=6)
args = ap.parse_args()
work = args.work.resolve()
arms = [("v1","seq"),("v1","bulk"),("f12","bulk"),("f12","seq")]
panels = [(32,1,1024),(4096,1,1024),(4096,4,2048),(65536,1,256)]
with args.output.open("x",newline="") as out, tempfile.TemporaryDirectory(dir=work) as tmp:
    temp = Path(tmp)
    cols = ["round","width","lanes","operations","corpus_sha256","format","value","stage","wall_ns","cpu_ns","file_bytes","write_calls","wchar","kernel_write_bytes","p95_ns","p99_ns","p999_ns","hwm_kib","pss_kib","verify_ns"]
    w = csv.DictWriter(out, fieldnames=cols, lineterminator="\n"); w.writeheader()
    for r in range(args.rounds):
        for width,lanes,n in panels:
            corpus = temp/"corpus"
            data = os.urandom(width*n)
            corpus.write_bytes(data)
            sha = hashlib.sha256(data).hexdigest()
            for j in range(len(arms)):
                form, val = arms[((-j if (r//4)%2 else j) + r) % len(arms)]
                with tempfile.TemporaryDirectory(dir=temp) as directory:
                    for label in ("write","recover","checkpoint","after"):
                        mode = "recover" if label == "after" else label
                        cmd = [str(work/("probe-"+form)),mode,val,directory,str(corpus),str(width),str(n),str(lanes)]
                        row = subprocess.check_output(cmd, text=True).strip().split("\t")
                        keys = {"write":cols[8:19],"recover":["wall_ns","cpu_ns","file_bytes","hwm_kib","pss_kib","verify_ns"],"checkpoint":["wall_ns","cpu_ns","file_bytes","hwm_kib","pss_kib"]}[mode]
                        assert row[0] == mode and len(row)==len(keys)+1
                        w.writerow(dict(round=r+1,width=width,lanes=lanes,operations=n,corpus_sha256=sha,format=form,value=val,stage=label,**dict(zip(keys,row[1:]))));out.flush()
