"""Paired public Write/Sync panel. Binaries are the unmodified reliability_probe example."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("--arm", action="append", required=True, help="label=compiled reliability_probe")
p.add_argument("--output", type=Path, required=True)
p.add_argument("--tmpdir", type=Path, required=True)
p.add_argument("--rounds", type=int, default=3)
a = p.parse_args()
arms = [(s.split("=", 1)[0], Path(s.split("=", 1)[1]).resolve()) for s in a.arm]
identity = {n: hashlib.sha256(b.read_bytes()).hexdigest() for n, b in arms}
with a.output.open("x", buffering=1) as out:
    for rnd, mode, callers, size, measure in itertools.product(
            range(a.rounds), ["write", "sync"], [1, 4], [64, 4096], ["throughput", "latency"]):
        n = 16384 if mode == "write" else 1024
        seed = 18491 + 107 * rnd
        start = (rnd + (size == 4096) + (callers == 4) + (measure == "latency")) % len(arms)
        order = arms[start:] + arms[:start]
        for position, (name, exe) in enumerate(order):
            with tempfile.TemporaryDirectory(dir=a.tmpdir) as d:
                argv = [mode, "write", measure, str(callers), str(size), str(n), str(seed), "1", "no", str(Path(d) / "db")]
                child = subprocess.run([exe, *argv], capture_output=True, text=True, check=True)
            out.write(json.dumps({"round":rnd, "arm":name, "order":position, "sha256":identity[name],
                                  "result":json.loads(child.stdout)}, separators=(",",":")) + "\n")
