"""Repeat the two most variable TCP profiles using private executable inodes."""
import argparse
import hashlib
import importlib.util
import itertools
import json
from pathlib import Path
import shutil
import tempfile

p = argparse.ArgumentParser()
p.add_argument("repo", type=Path)
p.add_argument("baseline", type=Path)
p.add_argument("candidate", type=Path)
p.add_argument("out", type=Path)
args = p.parse_args()
driver = args.repo / "research/encoded-engine/continuation/evidence/adoption/tcp-memory/run.py"
spec = importlib.util.spec_from_file_location("tcp", driver)
tcp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tcp)
args.out.mkdir(parents=True, exist_ok=True)
tcp.path = args.out
with tempfile.TemporaryDirectory(dir=args.out) as tmp, (args.out / "confirmation.jsonl").open("x") as out:
    files = {}
    for arm, src in [("A", args.baseline), ("AA", args.baseline), ("B", args.candidate)]:
        exe = Path(shutil.copy2(src, Path(tmp) / arm))
        files[arm] = (str(exe), hashlib.sha256(exe.read_bytes()).hexdigest())
    for i, order in enumerate(itertools.permutations(files)):
        for label, op, depth, width, n in tcp.profiles:
            if label not in {"get32", "mix32-p16", "hot-incr", "get65536"}:
                continue
            for arm in order:
                tcp.bins["nazo"], sha = files[arm]
                profile = (label, op, depth, width, n * (8 if label == "get65536" else 2))
                row = tcp.run("nazo", profile, i)
                row.update(arm=arm, sha256=sha, server_cpus=tcp.server_cpus, client_cpus=tcp.client_cpus)
                print(json.dumps(row, sort_keys=True), file=out, flush=True)
