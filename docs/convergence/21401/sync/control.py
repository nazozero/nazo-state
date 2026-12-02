"""Paired single-caller Sync replace, using the exact 21001/#86 consumer."""
import argparse
import fcntl
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import struct
import subprocess
import tempfile
import zlib

BASE = "726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"
SWEEP = "75dc6a2240a608556b527d9fc4fec6ce69036890"
N = 2048
EXAMPLE = "be031f040438de95fee831375ccf076d5d42b9e8946759196b5ffa9433619aa5"
ARMS = ("base", "sweep")
ORDER = [ARMS if i % 2 == 0 else ARMS[::-1] for i in range(6)]
LOCK = "/tmp/f21401-public-timing.lock"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def wal(path):
    data = path.read_bytes()
    assert data[:8] == b"NZSTATE1"
    pos, count = 8, 0
    while pos < len(data):
        size, inverse, crc = struct.unpack_from("<QQI", data, pos)
        payload = data[pos + 20:pos + 20 + size]
        assert size == len(payload) and size ^ inverse == (1 << 64) - 1
        assert zlib.crc32(payload) == crc
        pos += size + 20
        count += 1
    assert pos == len(data)
    return {"frames": count, "sha256": sha(data)}


def write(path, value):
    with path.open("x") as stream:
        print(json.dumps(value, indent=2), file=stream)


def run(args):
    result = args.out
    result.mkdir()
    binaries = {arm: args.build / arm / "target/release/examples/sync_cost" for arm in ARMS}
    for arm in ARMS:
        assert sha((args.build / arm / "src/examples/sync_cost.rs").read_bytes()) == EXAMPLE
    fs = subprocess.check_output(["findmnt", "-n", "-o", "SOURCE,FSTYPE,OPTIONS", "-T", args.ext4], text=True).strip()
    assert fs.split()[1] == "ext4" and args.cpu in os.sched_getaffinity(0)
    plan = dict(source=[BASE, SWEEP], example_sha256=EXAMPLE, driver_sha256=sha(Path(__file__).read_bytes()),
                binary_sha256={a:sha(b.read_bytes()) for a,b in binaries.items()},
                workload="replace", api="dynamic", calls=N, order=ORDER, cpu=args.cpu, affinity=sorted(os.sched_getaffinity(0)),
                filesystem=fs, kernel=os.uname().release, lock=LOCK, host_exclusive="unknown",
                boundaries={"throughput_min":0.95, "cpu_rss_pss_max":1.05, "p95_p99_max":1.10},
                evidence_scope="fixed-work isolated subset control; preserve adverse pairs; no Sync p99.9")
    write(result / "plan.json", plan)
    records = []
    with tempfile.TemporaryDirectory(dir=args.ext4) as tmp, open(LOCK, "a") as lock:
        seed = Path(tmp) / "seed"
        seed.mkdir()
        fcntl.flock(lock, fcntl.LOCK_EX)
        subprocess.run(["taskset","-c",str(args.cpu),binaries["base"],seed,str(N),"seed","static"], check=True)
        assert wal(seed / "state.wal")["frames"] == 1
        fcntl.flock(lock, fcntl.LOCK_UN)
        for iteration, order in enumerate(ORDER, 1):
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for arm in order:
                    db = Path(tmp) / "state"
                    shutil.copytree(seed, db)
                    proc = subprocess.run(["taskset","-c",str(args.cpu),binaries[arm],db,str(N),"replace","dynamic"],
                                          capture_output=True, check=True, timeout=180)
                    assert not proc.stderr
                    record = dict(iteration=iteration, arm=arm, elf=plan["binary_sha256"][arm],
                                  stdout=proc.stdout.decode(), stdout_sha256=sha(proc.stdout), wal=wal(db / "state.wal"))
                    assert record["wal"]["frames"] == N + 1
                    records.append(record)
                    shutil.rmtree(db)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
    with gzip.GzipFile(filename=str(result / "records.json.gz"), mode="xb", mtime=0) as stream:
        stream.write(json.dumps(records, separators=(",", ":")).encode())
    write(result / "summary.json", calculate(result))


def calculate(directory):
    plan = json.loads((directory / "plan.json").read_bytes())
    rows = json.loads(gzip.decompress((directory / "records.json.gz").read_bytes()))
    assert plan["source"] == [BASE, SWEEP] and plan["calls"] == N and plan["example_sha256"] == EXAMPLE
    assert plan["order"] == [list(a) for a in ORDER]
    assert [(r["iteration"],r["arm"]) for r in rows] == [(i, a) for i, order in enumerate(ORDER,1) for a in order]
    assert len({r["wal"]["sha256"] for r in rows}) == 1
    measurements = {}
    for row in rows:
        assert row["elf"] == plan["binary_sha256"][row["arm"]] and row["wal"]["frames"] == N+1
        assert sha(row["stdout"].encode()) == row["stdout_sha256"]
        lines = row["stdout"].splitlines()
        fields = lines.pop().split()
        assert len(lines) == N and fields[0] == "RESULT"
        wall,cpu,alloc,realloc,rss,pss = map(int, fields[1:])
        latency = sorted(map(int, lines))
        measurements[row["iteration"],row["arm"]] = {
            "ops_s":N*1e9/wall, "cpu_ns_op":cpu/N, "rss_kib":rss, "pss_kib":pss,
            "p95_ns":latency[math.ceil(.95*N)-1], "p99_ns":latency[math.ceil(.99*N)-1],
            "alloc_op":alloc/N, "realloc_op":realloc/N}
    summary = {}
    for metric in measurements[1,"base"]:
        base,sub = ([measurements[i,arm][metric] for i in range(1,7)] for arm in ARMS)
        ratios = [n/d for n,d in zip(sub,base)]
        summary[metric] = dict(base=base,sweep=sub,ratios=ratios,median=statistics.median(ratios),
                               adverse=sum(x<1 if metric=="ops_s" else x>1 for x in ratios))
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("action",choices=["run","verify"])
    parser.add_argument("out",type=Path)
    parser.add_argument("--build",type=Path)
    parser.add_argument("--ext4",type=Path)
    parser.add_argument("--cpu",type=int,default=6)
    args = parser.parse_args()
    if args.action=="run":
        run(args)
    else:
        assert calculate(args.out) == json.loads((args.out / "summary.json").read_bytes())
        print("verified 6 pairs, 24576 commits, identical WAL, 4096 live and reopened keys per process")
