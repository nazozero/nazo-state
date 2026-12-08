"""Paired closed-loop TCP probe. One logical mutation per counted command."""

import argparse
import concurrent.futures
import csv
import math
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time


def wire(*args):
    args = [v if isinstance(v, bytes) else str(v).encode() for v in args]
    return b"*%d\r\n" % len(args) + b"".join(
        b"$%d\r\n" % len(v) + v + b"\r\n" for v in args
    )


def reply(f):
    line = f.readline()
    if not line or line.startswith(b"-"):
        raise ValueError(line)
    if line[:1] == b"$":
        n = int(line[1:])
        if n < 0:
            return None
        v = f.read(n)
        assert f.read(2) == b"\r\n"
        return v
    return line[1:-2]


def cpu(pid):
    return sum(
        int(p.read_text().split()[0])
        for p in Path("/proc", str(pid), "task").glob("*/schedstat")
    )


def pss(pid):
    return int(
        next(
            line.split()[1]
            for line in Path("/proc", str(pid), "smaps_rollup").read_text().splitlines()
            if line.startswith("Pss:")
        )
    )


def run(exe, kivi, mode, op, depth, clients, batches, root, arm):
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        with socket.socket() as address:
            address.bind(("127.0.0.1", 0))
            port = address.getsockname()[1]
        argv = (
            [
                exe,
                "--bind",
                "127.0.0.1",
                "--port",
                str(port),
                "--threads",
                str(clients),
                "--dir",
                tmp,
                "--aof",
                "--appendfsync",
                "always" if mode == "sync" else "everysec",
                "--io-model",
                "tokio",
                "--update-check",
                "no",
            ]
            if kivi
            else [
                exe,
                "127.0.0.1:" + str(port),
                str(clients),
                tmp,
                mode + {"group": "-group", "published": "-published"}.get(arm, ""),
            ]
        )
        p = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        sockets = []
        try:
            for _ in range(300):
                try:
                    first = socket.create_connection(("127.0.0.1", port), 1)
                    break
                except OSError:
                    if p.poll() is not None:
                        raise ValueError("server exited")
                    time.sleep(0.01)
            else:
                raise TimeoutError("startup")
            sockets = [first] + [
                socket.create_connection(("127.0.0.1", port), 5)
                for _ in range(clients - 1)
            ]
            for s in sockets:
                s.settimeout(30)
                s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            files = [s.makefile("rb") for s in sockets]
            for sock, stream in zip(sockets, files):
                sock.sendall(wire("PING"))
                assert reply(stream) == b"PONG"
            val = b"x" * 16384
            work = []
            for c in range(clients):
                stream = []
                for group in range(batches):
                    ops = []
                    expect = []
                    seed = []
                    for i in range(depth):
                        key = f"{c}:{group}:{i}"
                        cmd = (
                            op
                            if op != "MIX"
                            else (
                                "INCR",
                                "SET_NX",
                                "EXPIRE",
                                "GETEX",
                                "GETDEL",
                                "PERSIST",
                                "DEL",
                                "MSET",
                            )[i % 8]
                        )
                        if cmd in ("GETEX", "GETDEL", "DEL", "EXPIRE", "SET_XX"):
                            seed.append(wire("SET", key, val))
                        if cmd == "PERSIST":
                            seed.append(wire("SET", key, val, "EX", 3600))
                        commands = {
                            "INCR": (("INCR", key), b"1"),
                            "GETEX": (("GETEX", key, "EX", 3600), val),
                            "GETDEL": (("GETDEL", key), val),
                            "DEL": (("DEL", key), b"1"),
                            "EXPIRE": (("EXPIRE", key, 3600), b"1"),
                            "PERSIST": (("PERSIST", key), b"1"),
                            "SET_NX": (("SET", key, val, "NX"), b"OK"),
                            "SET_XX": (("SET", key, b"y" * 16384, "XX"), b"OK"),
                            "MSET": (("MSET", key, val, key + "b", val), b"OK"),
                        }
                        args, want = commands[cmd]
                        ops.append(wire(*args))
                        expect.append(want)
                    if seed:
                        sockets[c].sendall(b"".join(seed))
                        assert all(reply(files[c]) == b"OK" for _ in seed)
                    stream.append((b"".join(ops), expect))
                work.append(stream)
            logfile = Path(tmp, "appendonly.aof" if kivi else "state.wal")
            size = logfile.stat().st_size if logfile.exists() else 0
            start = threading.Barrier(clients + 1)

            def client(c):
                result = []
                start.wait()
                for packet, expected in work[c]:
                    t = time.perf_counter_ns()
                    sockets[c].sendall(packet)
                    got = [reply(files[c]) for _ in expected]
                    result.append((time.perf_counter_ns() - t) / 1000)
                    assert got == expected
                return result

            with concurrent.futures.ThreadPoolExecutor(clients) as pool:
                jobs = [pool.submit(client, c) for c in range(clients)]
                cp = cpu(p.pid)
                mem = pss(p.pid)
                t = time.perf_counter()
                start.wait()
                times = [lat for job in jobs for lat in job.result()]
                elapsed = time.perf_counter() - t
                used = cpu(p.pid) - cp
            n = clients * batches * depth
            peak = int(
                next(
                    x.split()[1]
                    for x in Path("/proc", str(p.pid), "status")
                    .read_text()
                    .splitlines()
                    if x.startswith("VmHWM:")
                )
            )
            return (
                round(n / elapsed, 1),
                round(sorted(times)[math.ceil(len(times) * 0.99) - 1], 1),
                round(used / n / 1000, 2),
                mem,
                pss(p.pid),
                logfile.stat().st_size - size,
                peak,
            )
        finally:
            for s in sockets:
                s.close()
            p.kill()
            p.wait()


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--arms",
        nargs="+",
        required=True,
        help="name=executable (name kivi selects KiviDB)",
    )
    ap.add_argument("--root", required=True)
    ap.add_argument("--output", required=True)
    ap.add_argument(
        "--ops",
        nargs="+",
        default=[
            "INCR",
            "GETEX",
            "EXPIRE",
            "PERSIST",
            "DEL",
            "GETDEL",
            "SET_NX",
            "SET_XX",
            "MSET",
            "MIX",
        ],
    )
    ap.add_argument("--modes", nargs="+", default=["sync", "write"])
    ap.add_argument("--depths", type=int, nargs="+", default=[16])
    ap.add_argument("--rounds", type=int, default=4)
    ap.add_argument("--clients", type=int, default=4)
    ap.add_argument("--batches", type=int, default=16)
    a = ap.parse_args()
    with open(a.output, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(
            "arm mode op depth clients batches round qps batch_p99_us server_cpu_us_op pss_before_kib pss_after_kib log_bytes peak_rss_kib".split()
        )
        for r in range(a.rounds):
            for op in a.ops:
                for mode in a.modes:
                    for depth in a.depths:
                        for arm in (
                            a.arms[r % len(a.arms) :] + a.arms[: r % len(a.arms)]
                        ):
                            name, exe = arm.split("=", 1)
                            result = run(
                                exe,
                                name == "kivi",
                                mode,
                                op,
                                depth,
                                a.clients,
                                a.batches,
                                a.root,
                                name,
                            )
                            w.writerow(
                                [
                                    name,
                                    mode,
                                    op,
                                    depth,
                                    a.clients,
                                    a.batches,
                                    r + 1,
                                    *result,
                                ]
                            )
                            f.flush()
