#!/usr/bin/env python3
"""Match replies and actual write calls on a single bridge ELF."""
import argparse
import fcntl
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from panel75 import capture, compact, counters, LOCK, N, oracle, resp, sha


def run(args, policy, work, rep, stride):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    addr = ("127.0.0.1", port)
    command = ["taskset", "-c", str(args.aux), args.bridge, "nazo", str(port), policy]
    before = counters()["nr_throttled"]
    with tempfile.TemporaryFile() as log:
        with subprocess.Popen(command, stdout=log, stderr=log) as p:
            try:
                deadline = time.monotonic() + 5
                while True:
                    try:
                        with socket.create_connection(addr, 0.2) as sock, sock.makefile("rb") as inp:
                            sock.sendall(resp(b"PING"))
                            assert inp.readline() == b"+PONG\r\n"
                        break
                    except OSError:
                        if p.poll() is not None or time.monotonic() > deadline:
                            raise
                        time.sleep(0.01)
                assert oracle(addr) == 5
                # A complete first command with partial next command needs an
                # immediate reply. Sending the rest only after reading catches a stall.
                with socket.create_connection(addr, 2) as sock, sock.makefile("rb") as inp:
                    frame = resp(b"GET", b"m" * 16)
                    sock.sendall(frame + frame[:-3])
                    assert inp.readline() == b"$-1\r\n"
                    sock.sendall(frame[-3:])
                    assert inp.readline() == b"$-1\r\n"
                row, digest = capture(args.client, "redis", work, 64, args.cores, N, stride,
                                      0x75F400 + rep, f"{addr[0]}:{addr[1]}", p.pid)
                counts = []
                while len(counts) < 4 and time.monotonic() < deadline + 10:
                    log.seek(0)
                    counts = [tuple(map(int, line.split()[1:]))
                              for line in log.read().decode().splitlines() if line.startswith("flush ")]
                    commands_per_worker = N // 4 * row["keys_per_op"]
                    counts = [(commands, calls) for commands, calls in counts if commands == commands_per_worker]
                    if len(counts) < 4:
                        time.sleep(0.01)
                assert len(counts) == 4, (work, counts)
            finally:
                p.terminate()
                p.wait(timeout=5)
    return compact(row, digest) | {
        "policy": policy, "work": work, "rep": rep, "stride": stride,
        "worker_commands": sum(c for c, _ in counts), "worker_write_all": sum(c for _, c in counts),
        "throttled": counters()["nr_throttled"] - before,
    }


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--client", type=Path, required=True)
    p.add_argument("--bridge", type=Path, required=True)
    p.add_argument("--cores", type=lambda x: list(map(int, x.split(","))), required=True)
    p.add_argument("--aux", type=int, required=True)
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    a.output.with_suffix(".manifest.json").write_text(json.dumps({
        "client_sha256": sha(a.client), "bridge_sha256": sha(a.bridge), "cores": a.cores, "aux": a.aux,
    }, indent=2) + "\n")
    with a.output.open("x") as out, open(LOCK, "a") as lock:
        for rep in range(4):
            for work in ("read", "pipe_get4") if rep % 2 == 0 else ("pipe_get4", "read"):
                fcntl.flock(lock, fcntl.LOCK_EX)
                for stride in (0, 1) if rep % 2 == 0 else (1, 0):
                    off_first = (rep + stride) % 2 == 0
                    for policy in ("immediate", "coalesce") if off_first else ("coalesce", "immediate"):
                        row = run(a, policy, work, rep, stride)
                        out.write(json.dumps(row, separators=(",", ":")) + "\n")
                        out.flush()
                        print(rep, work, stride, policy, row["worker_write_all"], flush=True)
                fcntl.flock(lock, fcntl.LOCK_UN)


if __name__ == "__main__":
    main()

