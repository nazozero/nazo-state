"""Linux peak RSS, paired throughput, and cross-version checks for durable batch DEL."""
import argparse
import csv
import math
import resource
import signal
import sys
import tempfile
import time
from pathlib import Path

# Run from the repository root. Reuse its loopback RESP and SIGKILL helpers.
sys.path.insert(0, str(Path("research/path-decoupling/getex").resolve()))
from bench import Server, request


def peak(pid):
    return int(next(line.split()[1] for line in Path(f"/proc/{pid}/status").read_text().splitlines()
                    if line.startswith("VmHWM:")))


def measure(binary, mode, keys, width, hit, iterations, depth, high_water):
    keys = ([bytes([65 + i]) * width for i in range(keys)] if high_water else
            [i.to_bytes(2, "little") + bytes([65 + i]) * (width - 2) for i in range(keys)])
    delete = request(b"DEL", *keys)
    fill = request(b"MSET", *(part for k in keys for part in (k, b"x")))
    count = b":" + str(len(keys) if hit else 0).encode() + b"\r\n"
    with tempfile.TemporaryDirectory(dir=args.disk) as root:
        db = Server(binary, mode, root, args.cpu)
        try:
            if high_water and hit:
                for key in keys:
                    assert db.call(b"SET", key, b"x") == b"+OK"
            assert db.call(b"PING") == b"+PONG"
            include_fill = hit and not high_water
            packet = ((fill if include_fill else b"") + delete) * depth
            replies = ((b"+OK\r\n" if include_fill else b"") + count) * depth

            def batch():
                db.sock.sendall(packet)
                assert db.src.read(len(replies)) == replies

            for _ in range(0 if high_water else 8):
                batch()
            initial = peak(db.process.pid)
            cpu = lambda: time.clock_gettime_ns((~db.process.pid << 3) | 2)
            start_cpu = cpu()
            start = time.monotonic_ns()
            delays = []
            for _ in range(iterations // depth):
                then = time.monotonic_ns()
                batch()
                delays.append(time.monotonic_ns() - then)
            elapsed = time.monotonic_ns() - start
            return (round(iterations * 1e9 / elapsed, 2), round((cpu() - start_cpu) / iterations),
                    round(sorted(delays)[math.ceil(len(delays) * .99) - 1] / 1000, 2),
                    initial, peak(db.process.pid))
        finally:
            db.crash()


def fault(write_bin, read_bin, mode, partial):
    with tempfile.TemporaryDirectory(dir=args.disk) as root:
        db = Server(write_bin, mode, root, args.cpu, restore_signals=False)
        key = b"k\0" * 16384
        try:
            assert db.call(b"MSET", key, b"old", b"", b"empty") == b"+OK"
            if partial is not None:
                cap = (Path(root) / "state.wal").stat().st_size + partial
                resource.prlimit(db.process.pid, resource.RLIMIT_FSIZE, (cap, cap))
            db.sock.sendall(request(b"PING") + request(b"DEL", key, b"", key, b"missing"))
            assert db.reply() == b"+PONG"
            assert db.reply() == (b":2" if partial is None else b"-MISCONF storage operation failed")
            if partial is not None:
                assert db.src.read(1) == b""
        finally:
            db.crash()
        db = Server(read_bin, mode, root, args.cpu)
        try:
            assert db.call(b"GET", key) == (None if partial is None else b"old")
            assert db.call(b"GET", b"") == (None if partial is None else b"empty")
        finally:
            db.crash()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("panel", choices=["peak", "rate", "fault"])
    p.add_argument("baseline")
    p.add_argument("candidate")
    p.add_argument("disk")
    p.add_argument("--cpu", type=int, default=4)
    args = p.parse_args()
    if args.panel == "fault":
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        for writer, reader in [(args.baseline, args.candidate), (args.candidate, args.baseline)]:
            for mode in ["write", "sync"]:
                for extra in [None, 0, 7]:
                    fault(writer, reader, mode, extra)
        print("12 cross-version kill/reopen and append-failure cases passed")
    else:
        high_water = args.panel == "peak"
        cases = ([("write", 8, size, hit, 1, 1) for size, hit in
                  [(524288, False), (524288, True), (16384, False), (2097152, False)]]
                 if high_water else [("write", 16, 16, False, 4096, 8),
                                     ("write", 16, 16, True, 4096, 8),
                                     ("write", 8, 4096, False, 1024, 8),
                                     ("write", 8, 4096, True, 1024, 8),
                                     ("sync", 16, 16, True, 256, 1),
                                     ("write", 2, 16, False, 8192, 8)])
        out = csv.writer(sys.stdout)
        out.writerow("round binary policy keys key_bytes hit cycles depth cycles_s cpu_ns batch_p99_us initial_KiB peak_KiB".split())
        for i in range(4 if high_water else 6):
            for case in cases:
                arms = (args.baseline, args.candidate)
                for binary in arms if i % 2 == 0 else reversed(arms):
                    out.writerow([i, binary, *case, *measure(binary, *case, high_water)])
                    sys.stdout.flush()
