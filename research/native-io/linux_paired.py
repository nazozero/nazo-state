"""Reproduce the Linux TCP comparison on one machine. Run from a Git checkout."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import random
import shutil
import socket
import statistics
import subprocess as sp
import tempfile

BASE = "14851df222f968d3a28d2e65f2cdbf646b3de6f4"
MAIN = "9adddd0c39ce608e2e2b90dc70ddbcd242be2580"
NET = Path("crates/nazo-state-server/src")
ROOT = Path(sp.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())


def unpack(ref, dest, paths):
    dest.mkdir(parents=True, exist_ok=True)
    with sp.Popen(["git", "archive", ref, "--", *paths], cwd=ROOT, stdout=sp.PIPE) as source:
        sp.run(["tar", "xf", "-", "-C", dest], stdin=source.stdout, check=True)
        source.stdout.close()
        if source.wait() != 0:
            raise RuntimeError("git archive failed")


def build_all(temp, patch, io):
    paths = ["Cargo.toml", "Cargo.lock", "README.md", "rust-toolchain.toml",
             "src", "crates", "examples", "tests"]
    a = temp / "base"
    b = temp / "main"
    unpack(BASE, a, paths)
    unpack(MAIN, b, paths)
    # Pin one probe for every arm, including the baseline and both A/A labels.
    shutil.copyfile(io / "probe.rs", b / "examples/io_probe.rs")
    target = temp / "release-target"
    out = temp / "bins"
    out.mkdir()
    cmd = ["cargo", "build", "--release", "--locked", "--target-dir", str(target)]
    sp.run(cmd + ["-p", "nazo-state", "--features", "persistence", "--example", "io_probe"],
           cwd=b, check=True)
    shutil.copy2(target / "release/examples/io_probe", out / "probe")
    for name in ("base", "main", "old-reactor", "old-net", "compact-ready"):
        if name in ("base", "main"):
            source = temp / name
        else:
            source = temp / name
            unpack(MAIN, source, paths)
            if name == "old-reactor":
                old = (a / NET / "reactor.rs").read_text()
                (source / NET / "reactor.rs").write_text("use std::os::fd::AsRawFd;\n" + old.replace(
                    "//! Per-owner event loop, level-triggered readiness, bounded local work.",
                    "// Per-owner event loop, level-triggered readiness, bounded local work.", 1))
            elif name == "old-net":
                for file in ("main.rs", "reactor.rs", "admission.rs"):
                    shutil.copy2(a / NET / file, source / NET / file)
            else:
                shutil.copy2(patch, source / NET / "reactor.rs")
        variant_target = temp / ("target-" + name)
        sp.run(["cargo", "build", "--release", "--locked", "--target-dir", str(variant_target),
                "-p", "nazo-state-server"], cwd=source, check=True)
        shutil.copy2(variant_target / "release/nazo-state-server", out / name)
    return out


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def wrapper(target, name, argv):
    from shlex import join
    path = target / name
    path.write_text("#!/bin/sh\nexec " + join([str(x) for x in argv]) + ' "$@"\n')
    path.chmod(0o755)
    return path


def summarize(rows):
    from collections import defaultdict
    grouped = defaultdict(dict)
    for row in rows:
        if "wall_ns" in row and "round" in row:
            case = tuple(row.get(k) for k in ("mode", "clients", "depth", "bytes", "connection_limit"))
            grouped[case].setdefault(row["round"], {})[row["version"]] = row
    for case, blocks in grouped.items():
        for x, y in (("base-copy", "base"), ("main", "base"), ("old-reactor", "main"),
                     ("old-net", "main"), ("compact-ready", "main")):
            panels = [(block[x], block[y]) for block in blocks.values() if x in block and y in block]
            result = {}
            for key, access in (("throughput", lambda r: r["count"] / r["wall_ns"]),
                                ("p99", lambda r: r["p99_ns"]),
                                ("cpu", lambda r: r.get("cpu_ns_per_op")),
                                ("rss", lambda r: r.get("rss_after_bytes"))):
                ratios = [access(a) / access(b) for a, b in panels if access(a) and access(b)]
                if ratios:
                    result[key] = [round(statistics.median(ratios), 4),
                                   sum(v > 1 for v in ratios), len(ratios)]
            print("TCP-PAIRED", json.dumps([case, x, y, result]), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True, help="compact-ready reactor.rs")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--prebuilt", type=Path)
    parser.add_argument("--blocks", type=int, default=6)
    parser.add_argument("--placement", choices=("shared", "split"), default="shared")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if (out / "results.jsonl").exists():
        raise RuntimeError("Use a fresh output directory for a new experiment")
    os.environ["NATIVE_IO_RESULTS"] = str(out)
    io = ROOT / "research/native-io"
    spec = importlib.util.spec_from_file_location("native_bench", io / "run.py")
    bench = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(bench)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        builds = args.prebuilt.resolve() if args.prebuilt else build_all(tmp, args.candidate, io)
        names = ["base", "base-copy", "main", "old-reactor", "old-net", "compact-ready"]
        binaries = {n: builds / ("base" if n == "base-copy" else n) for n in names}
        probe = builds / "probe"
        cpus = sorted(os.sched_getaffinity(0))
        bench.record(base=BASE, main=MAIN, cpu_affinity=cpus, placement=args.placement,
                     build_hashes={n: digest(b) for n, b in {**binaries, "probe": probe}.items()})
        if args.placement == "split":
            if len(cpus) < 4:
                raise RuntimeError("split placement needs at least four schedulable CPUs")
            mid = len(cpus) // 2
            def mask(ids):
                return ",".join(map(str, ids))
            binaries = {n: wrapper(tmp, "taskset-" + n, ["taskset", "-c", mask(cpus[:mid]), b])
                        for n, b in binaries.items()}
            probe = wrapper(tmp, "taskset-probe", ["taskset", "-c", mask(cpus[mid:]), probe])
        for name in ("base", "main", "old-reactor", "old-net", "compact-ready"):
            bench.controls(binaries[name], name, tmp)
        rng = random.Random(149150)
        order = []
        for block in range(args.blocks):
            if block % 2 == 0:
                order = rng.sample(names, len(names))
            else:
                order = order[::-1]
            for name in order:
                bench.bench(binaries[name], name, probe, block)
                bench.bench(binaries[name], name, probe, block, limit=1)
                # Drain buffered continuations while another connection leaves a large reply blocked.
                with bench.launch(binaries[name], name) as (port, proc), bench.connect(port) as slow:
                    large = b"x" * 131072
                    slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 8192)
                    slow.sendall(bench.frame(b"SET", b"backlog", large) + bench.frame(b"SET", b"k", b"v" * 24))
                    bench.expect(slow, b"+OK\r\n" * 2)
                    slow.sendall(bench.frame(b"GET", b"backlog") * 96)
                    command = [str(probe), "tcp", f"127.0.0.1:{port}", "4", "256"]
                    sp.run(command + ["80", "24"], check=True, capture_output=True, timeout=30)
                    cpu = bench.cpu_seconds(proc)
                    row = json.loads(sp.check_output(command + ["1200", "24"], timeout=90))
                    bench.record(version=name, mode="slow-peer-get", clients=4, depth=256, bytes=24,
                                 connection_limit=16, round=block, rss_after_bytes=proc.memory_info().rss,
                                 **bench.cpu_result(bench.cpu_seconds(proc)-cpu, row["count"]), **row)
            summarize([json.loads(line) for line in (out / "results.jsonl").read_text().splitlines()])


if __name__ == "__main__":
    main()
