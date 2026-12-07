"""Compare the same field driver in separate processes; the control repeat is byte-identical."""
from pathlib import Path
import argparse
import csv
import hashlib
import itertools
import json
import os
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("before", type=Path)
p.add_argument("after", type=Path)
p.add_argument("output", type=Path)
p.add_argument("device", type=Path)
p.add_argument("--mode", choices=["memory","write","sync"], required=True)
p.add_argument("--cpu", type=int, required=True)
a = p.parse_args()
os.sched_setaffinity(0, {a.cpu})
binaries = {"before": a.before.resolve(), "same": a.before.resolve(), "after": a.after.resolve()}
sizes = ((32, 1048576, 2048), (4096, 524288, 1024), (524288, 65536, 128))
a.output.mkdir(exist_ok=True)
with (a.output / (a.mode + ".csv")).open("w") as stream:
    out = csv.writer(stream, lineterminator="\n")
    out.writerow("round,arm,api,bytes,count,wall_ns,cpu_ns,samples,p95_ns,p99_ns,p999_ns,directory_bytes,reopen_ns".split(","))
    for i, order in enumerate(itertools.permutations(binaries), 1):
        for width, memory_count, durable_count in sizes:
            for api in ("field", "whole"):
                # The large whole-update control copies its entire value.
                count = (memory_count if api == "field" else min(memory_count, 8192 if width == 524288 else memory_count)) if a.mode == "memory" else durable_count
                for arm in order:
                    with tempfile.TemporaryDirectory(dir=a.device) as temp:
                        r = subprocess.check_output([binaries[arm],a.mode,api,str(width),str(count),temp], text=True)
                    out.writerow([i,arm,api,width,*next(csv.reader([r]))])
                stream.flush()
identity = {k: hashlib.sha256(p.read_bytes()).hexdigest() for k,p in binaries.items()}
(a.output / "binaries.json").write_text(json.dumps(identity, indent=2)+"\n")
