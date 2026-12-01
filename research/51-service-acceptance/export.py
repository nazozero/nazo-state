"""Emit bounded textual receipts per role, preserving binary-free access to the results."""
from pathlib import Path
import json
for file in sorted(Path("results").rglob("*")):
    if file.name in ("driver.json","summary.json","environment.txt","binaries.sha256","driver.err"):
        print("U51FILE",str(file),json.dumps(file.read_text()))
    elif file.suffix==".jsonl" and file.name not in ("samples.jsonl","resource.jsonl"):
        for line in file.read_text().splitlines():
            row=json.loads(line)
            for k in ("worst","resource_samples"):
                row.pop(k,None)
            for k in ("trace",):
                for v in row.get(k,{}).values():
                    v.pop("spans",None)
                    v.pop("worst_overlapping_requests",None)
            if "sync" in row: row["sync"].pop("worst",None)
            print("U51ROW",file.name,json.dumps(row,separators=(",",":")))
    elif file.name=="resource.jsonl":
        for line in file.read_text().splitlines():
            r=json.loads(line)
            if "processes" in r["data"]:
                for proc in r["data"]["processes"].values():
                    proc.pop("io",None)
                r["data"].pop("sockstat_context",None)
            print("U51RES",json.dumps(r,separators=(",",":")))
