"""Compare A/AA/B at matched 4- and 5-byte nanosecond varint widths on a real WAL volume."""
import argparse
import csv
import gzip
import hashlib
import itertools
import json
import os
from pathlib import Path
import shutil
import statistics
import struct
import subprocess
import tempfile
import time
import zlib

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("baseline", type=Path)
p.add_argument("candidate", type=Path)
p.add_argument("output", type=Path)
p.add_argument("wal_volume", type=Path)
p.add_argument("--clock", choices=("normal", "fixed"), required=True)
args = p.parse_args()
out = args.output.resolve()
out.mkdir(exist_ok=True, parents=True)
args.wal_volume.mkdir(exist_ok=True, parents=True)
sizes = (100_000_000, 500_000_000)
count = 1024
cpu = min(os.sched_getaffinity(0))
scripts = Path(__file__).resolve().parent
identity = {"clock": args.clock, "processor": cpu, "ops": count, "seconds_utc": 2_100_000_000,
            "rust": subprocess.check_output(["rustc", "-Vv"], text=True)}

def read_wal(path, expected_payload):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        header = stream.read(8)
        assert header == b"NZSTATE1"
        digest.update(header)
        for _ in range(count + 1):
            header = stream.read(20)
            length, inverse, checksum = struct.unpack("<QQI", header)
            assert length == expected_payload and inverse == (length ^ ((1 << 64) - 1))
            payload = stream.read(length)
            assert len(payload) == length and zlib.crc32(payload) == checksum
            digest.update(header)
            digest.update(payload)
        assert not stream.read(1)
    return digest.hexdigest()

with tempfile.TemporaryDirectory() as td:
    tmp = Path(td)
    bins = {}
    for arm, src in (("A", args.baseline.resolve()), ("B", args.candidate.resolve())):
        tree = tmp / arm
        tree.mkdir()
        for name in ("Cargo.toml", "README.md", "Cargo.lock"):
            shutil.copyfile(src / name, tree / name)
        for name in ("src", "crates", "examples"):
            shutil.copytree(src / name, tree / name)
        shutil.copyfile(scripts / "matched.rs", tree / "examples/field_width.rs")
        target = tree / "target"
        subprocess.run(["cargo", "build", "--release", "--locked", "--features", "fixed-clock",
                        "--target-dir", str(target), "--example", "field_width"], cwd=tree, check=True)
        bins[arm] = target / "release/examples/field_width"
        identity[arm] = {"exe_sha256": hashlib.sha256(bins[arm].read_bytes()).hexdigest(),
                         "revision": subprocess.check_output(["git", "-C", str(src), "rev-parse",
                                                             "HEAD", "HEAD:src"], text=True).splitlines()}
    assert identity["A"]["revision"][0] == "7d8481a85a79b727440be9f14f019db0a92627f6"
    assert identity["A"]["exe_sha256"] != identity["B"]["exe_sha256"]
    (out / "identity.json").write_text(json.dumps(identity, indent=2) + "\n")
    bins["AA"] = bins["A"]
    fingerprints = {}
    os.sched_setaffinity(0, {cpu})
    stat_names = ["minflt", "majflt", "dirty", "writeback", "dirtied", "written"]
    stats = [side + "_" + name for side in ("before", "after") for name in stat_names]
    with (out / "widths.csv").open("w", newline="") as dest, gzip.open(out / "per_call.csv.gz", "wt") as trace:
        writer = csv.writer(dest)
        writer.writerow(["round","width_ns","order","arm","clock","n","wall_ns","cpu_ns","p99_ns",
                         "top11_median_cpu_ns","top11_median_wall_minus_cpu_ns","payload_bytes",
                         "wal_bytes","wal_sha256","post_fsync_ns",*stats])
        trace.write("round,width_ns,order,arm,sequence,wall_ns,cpu_ns\n")
        for r, order in enumerate(itertools.permutations(("A","AA","B"))):
            width_order = sizes if r % 2 == 0 else tuple(reversed(sizes))
            for nano in width_order:
                for idx, arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=args.wal_volume) as directory:
                        trace_file = tmp / "calls.csv"
                        tokens = subprocess.check_output([str(bins[arm]), directory, str(trace_file), str(nano),
                                                          str(count), args.clock], text=True).strip().split(",")
                        wall, cost, *system = map(int, tokens)
                        assert len(system) == len(stats)
                        sam = [tuple(map(int, l.split(","))) for l in trace_file.read_text().splitlines()]
                        assert len(sam) == count
                        for n, (w,c) in enumerate(sam):
                            trace.write(f"{r+1},{nano},{idx+1},{arm},{n},{w},{c}\n")
                        tail = sorted(sam, reverse=True)[:11]  # P99 at n=1024 is 11th largest.
                        path = Path(directory) / "state.wal"
                        start = time.monotonic_ns()
                        with path.open("r+b") as f:
                            os.fdatasync(f.fileno())
                        drain = time.monotonic_ns() - start
                        payload = 524313 if nano == sizes[0] else 524314
                        digest = read_wal(path, payload)
                        if args.clock == "fixed":
                            assert fingerprints.setdefault(nano, digest) == digest
                        writer.writerow([r+1,nano,idx+1,arm,args.clock,count,wall,cost,min(w for w,c in tail),
                                         statistics.median(c for w,c in tail),
                                         statistics.median(w-c for w,c in tail),
                                         payload,path.stat().st_size,digest,drain,*system])
                        dest.flush()
