"""Durable MSET loopback A/B, including process-death and partial-write checks."""
import argparse
import csv
import math
from pathlib import Path
import resource
import signal
import sys
import tempfile
import time

sys.path.insert(0, str(Path("research/path-decoupling/getex").resolve()))
from bench import Server, request


def measure(binary, policy, width, distinct, count, depth):
    keys = [b"k\0" + bytes([i % distinct]) for i in range(8)]
    with tempfile.TemporaryDirectory(dir=args.disk) as root:
        db = Server(binary, policy, root, args.cpu)
        try:
            packets = []
            for version in range(2):
                parts = [(key, bytes([i + 8 * version]) * width) for i, key in enumerate(keys)]
                packets.append(request(b"MSET", *(arg for pair in parts for arg in pair)) * depth)
            def send(i):
                db.sock.sendall(packets[i % 2])
                assert db.src.read(5 * depth) == b"+OK\r\n" * depth
            send(1)
            cpu = lambda: time.clock_gettime_ns((~db.process.pid << 3) | 2)
            start_cpu = cpu()
            start = time.monotonic_ns()
            delays = []
            for i in range(count // depth):
                before = time.monotonic_ns()
                send(i)
                delays.append(time.monotonic_ns() - before)
            elapsed = time.monotonic_ns() - start
            per_op = (cpu() - start_cpu) / count
            peak = next(int(line.split()[1]) for line in
                        Path(f"/proc/{db.process.pid}/status").read_text().splitlines()
                        if line.startswith("VmHWM:"))
            for i in range(8 - distinct, 8):
                assert db.call(b"GET", keys[i]) == bytes([i + 8 * ((len(delays)-1) % 2)]) * width
            return (round(count * 1e9 / elapsed), round(per_op),
                    round(sorted(delays)[math.ceil(len(delays) * .99) - 1] / 1000), peak)
        finally:
            db.crash()


def fault(writer, reader, policy, partial):
    with tempfile.TemporaryDirectory(dir=args.disk) as root:
        db = Server(writer, policy, root, args.cpu, restore_signals=False)
        try:
            assert db.call(b"MSET", b"", b"old", b"b\0", b"old") == b"+OK"
            if partial is not None:
                size = (Path(root) / "state.wal").stat().st_size + partial
                resource.prlimit(db.process.pid, resource.RLIMIT_FSIZE, (size, size))
            reply = db.call(b"MSET", b"", b"shadow", b"b\0", b"new", b"", b"x" * 16384)
            assert reply == (b"+OK" if partial is None else b"-MISCONF storage operation failed")
        finally:
            db.crash()
        db = Server(reader, policy, root, args.cpu)
        try:
            assert db.call(b"GET", b"") == (b"x" * 16384 if partial is None else b"old")
            assert db.call(b"GET", b"b\0") == (b"new" if partial is None else b"old")
        finally:
            db.crash()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("panel", choices=["rate", "fault"])
    p.add_argument("baseline")
    p.add_argument("candidate")
    p.add_argument("disk")
    p.add_argument("--cpu", type=int, default=6)
    p.add_argument("--rounds", type=int, default=6)
    args = p.parse_args()
    arms = (args.baseline, args.candidate)
    if args.panel == "fault":
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        for writer, reader in [arms, arms[::-1]]:
            for policy in ["write", "sync"]:
                for partial in [None, 0, 7, 10000]:
                    fault(writer, reader, policy, partial)
        print("16 cross-version MSET kill/reopen or append-failure cases passed")
    else:
        out = csv.writer(sys.stdout)
        out.writerow("round arm policy bytes distinct commands depth ops_s cpu_ns batch_p99_us peak_kib".split())
        for r in range(args.rounds):
            for case in [("write", 16, 8, 2048, 8), ("write", 4096, 8, 1024, 8),
                         ("write", 524288, 1, 128, 1), ("write", 524288, 8, 128, 1),
                         ("sync", 16384, 8, 256, 1), ("sync", 524288, 2, 128, 1)]:
                for ix in ([0, 1] if r % 2 == 0 else [1, 0]):
                    out.writerow([r, "AB"[ix], *case, *measure(arms[ix], *case)])
                    sys.stdout.flush()
