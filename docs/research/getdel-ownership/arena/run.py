"""Run paired glibc arena policies on the same Nazo payload-allocation experiment."""
import csv
import fcntl
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

binary, out_path = map(lambda p: Path(p).resolve(), sys.argv[1:3])
here = Path(__file__).resolve().parent
pairs = list(itertools.product(("central", "rotate"), ("getdel", "hold"), (0, 4)))
source_id = hashlib.file_digest(binary.open("rb"), "sha256").hexdigest()
with tempfile.TemporaryDirectory() as scratch, out_path.open("x") as out, open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
    folder = Path(scratch)
    library = folder / "count.so"
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                    "-o", str(library), str(here / "count.c")], check=True)
    common = dict(os.environ)
    for n in ("GLIBC_TUNABLES", "MALLOC_ARENA_MAX", "MALLOC_ARENA_TEST", "LD_PRELOAD"):
        if common.get(n): raise ValueError(f"set up clean glibc environment before running: {n}")
    xml = folder / "malloc-info.xml"
    common.update(LD_PRELOAD=str(library), GETDEL_MALLOC_INFO_PATH=str(xml))
    writer = None
    for rep in range(4):
        order = pairs.copy()
        random.Random(0x42A001 + rep).shuffle(order)
        for producer, op, stride in order:
            ab = ("default", "one") if rep % 2 == 0 else ("one", "default")
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for position, policy in enumerate(ab):
                    env = common.copy()
                    if policy == "one":
                        env["GLIBC_TUNABLES"] = "glibc.malloc.arena_max=1"
                    xml.unlink(missing_ok=True)
                    cmd = [binary, "nazo", op, producer, "524288", str(stride), "1,2,3,4", "0"]
                    data = json.loads(subprocess.check_output(cmd, env=env, timeout=60))
                    root = ET.parse(xml).getroot()
                    assert root.tag == "malloc"
                    heaps = len(root.findall("heap"))
                    assert heaps >= 1 and (policy == "default" or heaps == 1)
                    assert data["verified"] == data["n"] == 524288 and data["workers"] == 4
                    assert data["samples"] == data["release_samples"] == (131072 if stride else 0)
                    if stride: assert data["release_p999"] >= data["p999"] > 0
                    row = dict(rep=rep, position=position, policy=policy, heaps=heaps, elf=source_id)
                    row.update({k:v for k,v in data.items() if not isinstance(v, dict)})
                    for when in ("before", "retained_memory", "after"):
                        for k in ("rss_kib", "pss_kib"):
                            row[f"{when}_{k}"] = data[when][k]
                    if writer is None:
                        writer=csv.DictWriter(out, fieldnames=list(row)); writer.writeheader()
                    writer.writerow(row); out.flush()
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
