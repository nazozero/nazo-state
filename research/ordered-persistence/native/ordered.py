"""Compare the separate/ordered public APIs on ordinary or extent WALs."""

import argparse
import csv
import hashlib
import os
from pathlib import Path
import resource
import struct
import subprocess
import tempfile
import zlib


def ordinary_wal(directory):
    data = (directory / "state.wal").read_bytes()
    assert data[:8] == b"NZSTATE1"
    pos = 8
    frames = 0
    while pos < len(data):
        length, inverse, crc = struct.unpack_from("<QQI", data, pos)
        payload = data[pos + 20 : pos + 20 + length]
        assert length ^ inverse == (1 << 64) - 1
        assert len(payload) == length and zlib.crc32(payload) == crc
        pos += 20 + length
        frames += 1
    return frames, data


def extent_wal(directory):
    frames = {}
    for file in [*directory.glob("*.data"), *directory.glob("*.write")]:
        data = file.read_bytes()
        pos = 0
        while pos + 45 <= len(data) and any(data[pos : pos + 45]):
            _, seq, size, inverse, crc = struct.unpack_from("<QQQQI", data, pos)
            assert inverse == (1 << 64) - 1 - size
            body = data[pos + 45 : pos + 45 + size]
            assert len(body) == size and zlib.crc32(body) == crc
            assert seq not in frames
            frames[seq] = body
            pos += 45 + size
    assert sorted(frames) == list(range(1, len(frames) + 1))
    return len(frames), b"".join(frames[k] for k in sorted(frames))


def child_cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def run(args, mode, arm, groups, probe):
    with tempfile.TemporaryDirectory(dir=args.root) as name:
        directory = Path(name)
        env = os.environ.copy()
        if probe:
            env.update(
                LD_PRELOAD=str(probe), SINGLE_PROBE_OUTPUT=str(directory / "count")
            )
        if args.kind == "extent":
            subprocess.run([args.binary_dir / "init_extent", directory], check=True)
        before = child_cpu()
        output = subprocess.check_output(
            [
                "taskset",
                "-c",
                str(args.cpu),
                args.binary_dir / "ordered",
                directory,
                mode,
                arm,
                str(groups),
            ],
            env=env,
            text=True,
        )
        cpu_us = (child_cpu() - before) * 1e6 / (groups * 16)
        ops, p99 = map(float, output.split(","))
        count, data = (extent_wal if args.kind == "extent" else ordinary_wal)(directory)
        assert count == groups * 16
        counters = (directory / "count").read_text().strip() if probe else ""
        return [
            ops,
            p99,
            cpu_us,
            count,
            len(data),
            hashlib.sha256(data).hexdigest(),
            counters,
        ]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", required=True, type=Path)
    ap.add_argument("--output", required=True, type=Path)
    ap.add_argument("--kind", required=True, choices=["ordinary", "extent"])
    ap.add_argument("--binary-dir", required=True, type=Path)
    ap.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    args = ap.parse_args()
    args.binary_dir = args.binary_dir.resolve()
    here = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as build, args.output.open("w", newline="") as f:
        probe = Path(build, "probe.so")
        subprocess.run(
            [
                "cc",
                "-shared",
                "-fPIC",
                "-O2",
                here / (args.kind + ".c"),
                "-ldl",
                "-o",
                probe,
            ],
            check=True,
        )
        writer = csv.writer(f)
        writer.writerow(
            "policy pair arm ops_s batch_p99_us cpu_us_op_including_reopen frames bytes sha256 probe_write_writev_fdatasync".split()
        )
        rounds, sync_groups, write_groups = (
            (4, 32, 1024) if args.kind == "extent" else (6, 64, 2048)
        )
        for index in range(rounds):
            for mode in (("write", "sync") if index % 2 else ("sync", "write")):
                for arm in (
                    ("ordered", "separate") if index % 2 else ("separate", "ordered")
                ):
                    row = run(
                        args,
                        mode,
                        arm,
                        sync_groups if mode == "sync" else write_groups,
                        None,
                    )
                    writer.writerow([mode, index, arm, *row])
                    f.flush()
        for mode in ("sync", "write"):
            for arm in ("separate", "ordered"):
                writer.writerow([mode, "probe", arm, *run(args, mode, arm, 16, probe)])


if __name__ == "__main__":
    main()
