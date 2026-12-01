#!/usr/bin/env python3
"""Matched TCP comparison using the fixed #71 client and official server binaries."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import socket
import subprocess
import tempfile
import time

ARMS = ("nazo", "kevy", "redis", "valkey")
ORDER = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
CASES = (("read", 64), ("mix20", 64), ("read", 4096), ("pipe_get4", 64))
LOCK = "/tmp/nazo-state-round5-timing.lock"
N = 131072
KEYS = 8192


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def counters():
    path = Path("/sys/fs/cgroup/cpu/cpu.stat")
    if not path.exists():
        path = Path("/sys/fs/cgroup/cpu.stat")
    return dict((k, int(v)) for k, v in (line.split() for line in path.read_text().splitlines()))


def resp(*args):
    return f"*{len(args)}\r\n".encode() + b"".join(
        b"$" + str(len(a)).encode() + b"\r\n" + a + b"\r\n" for a in args
    )


def oracle(addr):
    key = bytes((0, 255, 13, 10, *range(12)))
    missing = bytes(reversed(key))
    data = b"\x00\xff\r\n"
    with socket.create_connection(addr, 3.0) as sock, sock.makefile("rb") as inp:
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        frame = resp(b"SET", key, data)
        sock.sendall(frame[:-3])
        sock.sendall(frame[-3:])
        assert inp.readline() == b"+OK\r\n"
        sock.sendall(resp(b"GET", key) + resp(b"GET", missing) + resp(b"SET", key, b"") + resp(b"GET", key))
        assert inp.readline() == b"$4\r\n" and inp.read(6) == data + b"\r\n"
        assert inp.readline() == b"$-1\r\n"
        assert inp.readline() == b"+OK\r\n"
        assert inp.readline() == b"$0\r\n" and inp.read(2) == b"\r\n"
    return 5


@contextlib.contextmanager
def server(arm, binary, bridge, aux):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    addr = ("127.0.0.1", port)
    with tempfile.TemporaryDirectory(prefix="nazo75-") as root, tempfile.TemporaryFile() as log:
        if arm in ("nazo", "kevy"):
            args = [bridge, arm, str(port)]
        else:
            args = [
                binary, "--bind", addr[0], "--port", str(port), "--protected-mode", "yes",
                "--save", "", "--appendonly", "no", "--dir", root, "--maxmemory", "0",
                "--maxmemory-policy", "noeviction", "--io-threads", "1", "--daemonize", "no",
            ]
        with subprocess.Popen(["taskset", "-c", str(aux), *args], stdout=log, stderr=log) as process:
            try:
                deadline = time.monotonic() + 5
                while True:
                    try:
                        with socket.create_connection(addr, 0.2) as sock, sock.makefile("rb") as inp:
                            sock.sendall(resp(b"PING"))
                            if inp.readline() != b"+PONG\r\n":
                                raise RuntimeError("PING mismatch")
                        break
                    except OSError:
                        if process.poll() is not None or time.monotonic() > deadline:
                            log.seek(0)
                            raise RuntimeError((arm, log.read().decode(errors="replace")[-2000:]))
                        time.sleep(0.01)
                yield addr, process.pid, oracle(addr)
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def capture(client, arm, work, size, cores, n, stride, seed, addr="-", pid=0):
    pin = ",".join(map(str, cores))
    command = [
        "taskset", "-c", pin, client, arm, work, str(len(cores)), str(KEYS), str(size),
        str(n // len(cores)), str(stride), "uniform", str(seed), pin, "256", addr, str(pid),
    ]
    output = subprocess.check_output(command, timeout=100)
    row = json.loads(output)
    assert row["oracle_passed"] and row["oracle_keys"] == KEYS and row["errors"] == 0
    assert row["operations"] == n and row["peak"]["rss_kib"] and row["peak"]["pss_kib"]
    if stride:
        for name in ("api", "request"):
            assert row[name]["samples"] == n // stride
            assert sum(count for _, count in row[name]["bins"]) == n // stride
    return row, hashlib.sha256(output).hexdigest()


def compact(row, digest):
    data = {key: row[key] for key in (
        "operations", "keys_per_op", "wall_ns", "cpu_ns", "server_cpu_ns",
        "worker_cpu_ns", "errors", "oracle_keys", "peak",
    )}
    for name in ("api", "request"):
        data[name] = {k: row[name][k] for k in ("samples", "p95", "p99", "p999")}
    data["raw_sha256"] = digest
    return data


def main():
    p = argparse.ArgumentParser()
    for name in ("client", "bridge", "redis", "valkey", "output"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--cores", required=True)
    p.add_argument("--aux", type=int, required=True)
    p.add_argument("--smoke", action="store_true")
    p.add_argument("--single", action="store_true", help="run only repeated 64-byte GET")
    args = p.parse_args()
    cores = list(map(int, args.cores.split(",")))
    assert len(cores) == 4 and len(set(cores + [args.aux])) == 5
    assert set(cores + [args.aux]) <= os.sched_getaffinity(0)
    binaries = {key: getattr(args, key).resolve() for key in ("client", "bridge", "redis", "valkey")}
    ident = {key: sha(path) for key, path in binaries.items()}
    versions = {key: subprocess.check_output([binaries[key], "--version"], text=True).strip()
                for key in ("redis", "valkey")}
    fields = {"cpu model": "model name", "hypervisor": "Hypervisor vendor"}
    cpu_info = Path("/proc/cpuinfo").read_text()
    manifest = {
        "bin_sha256": ident, "versions": versions, "kernel": platform.release(), "arch": platform.machine(),
        "cores": cores, "aux": args.aux, "affinity": sorted(os.sched_getaffinity(0)),
        "topology": {i: Path(f"/sys/devices/system/cpu/cpu{i}/topology/thread_siblings_list").read_text().strip()
                     for i in cores + [args.aux]},
        "cpu_model": next((s.split(":", 1)[1].strip() for s in cpu_info.splitlines()
                           if s.startswith(fields["cpu model"])), ""),
        "cpu_cgroup": {str(path): path.read_text().strip() for path in map(Path, (
            "/sys/fs/cgroup/cpu/cpu.cfs_quota_us", "/sys/fs/cgroup/cpu/cpu.cfs_period_us",
            "/sys/fs/cgroup/cpu.max", "/proc/self/cgroup")) if path.exists()},
        "keys": KEYS, "n": N, "plan": ORDER, "clock_tick": os.sysconf("SC_CLK_TCK"),
    }
    args.output.with_suffix(".manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    with args.output.open("x") as f, open(LOCK, "a") as lock:
        def save(row, digest, **metadata):
            f.write(json.dumps(metadata | compact(row, digest), separators=(",", ":")) + "\n")
            f.flush()
        cases = CASES[:1] if args.smoke or args.single else CASES
        for rep, indexes in enumerate(ORDER[:1] if args.smoke else ORDER):
            seed = 0x75F000 + rep
            chosen = cases[rep % len(cases):] + cases[:rep % len(cases)]
            for work, size in chosen:
                fcntl.flock(lock, fcntl.LOCK_EX)
                for stride in ((0,) if args.smoke else ((0, 1) if rep % 2 == 0 else (1, 0))):
                    for i in indexes if stride == 0 else reversed(indexes):
                        arm = ARMS[i]
                        before = counters()["nr_throttled"]
                        n = 64 if args.smoke else N
                        with server(arm, binaries.get(arm), binaries["bridge"], args.aux) as (addr, pid, wire_oracle):
                            row, digest = capture(binaries["client"], "redis", work, size, cores, n, stride,
                                                  seed, f"{addr[0]}:{addr[1]}", pid)
                        save(row, digest, context="tcp", arm=arm, work=work, size=size, rep=rep,
                             stride=stride, seed=seed, wire_oracle=wire_oracle,
                             throttled=counters()["nr_throttled"] - before)
                        print("tcp", rep, work, size, stride, arm,
                              round(n * row["keys_per_op"] * 1e9 / row["wall_ns"]), flush=True)
                if work != "pipe_get4" and not args.smoke and size == 64:
                    for n in (N, 4194304):
                        for arm in tuple(a for a in (ARMS[i] for i in indexes) if a in ("nazo", "kevy")):
                            before = counters()["nr_throttled"]
                            row, digest = capture(binaries["client"], arm, work, size, cores, n, 0, seed)
                            save(row, digest, context="embedded", arm=arm, work=work, size=size, rep=rep,
                                 stride=0, seed=seed, throttled=counters()["nr_throttled"] - before)
                fcntl.flock(lock, fcntl.LOCK_UN)


if __name__ == "__main__":
    main()

