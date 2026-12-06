"""Check compound Memory/Sync operations and acknowledged state under contention."""
import argparse
from array import array
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def frame(*parts):
    return b"*%d\r\n" % len(parts) + b"".join(
        b"$%d\r\n" % len(p) + p + b"\r\n" for p in parts
    )


def reply(stream):
    line = stream.readline()
    assert line.endswith(b"\r\n"), line
    if line.startswith(b"$") and line != b"$-1\r\n":
        size = int(line[1:])
        data = stream.read(size)
        assert len(data) == size and stream.read(2) == b"\r\n"
        return data
    if line.startswith(b"*"):
        return [reply(stream) for _ in range(int(line[1:]))]
    return line[:-2]


@contextmanager
def peer(port):
    with socket.create_connection(("127.0.0.1", port), timeout=30) as sock, sock.makefile("rb") as reader:
        yield sock, reader


def command(connection, *parts):
    sock, reader = connection
    sock.sendall(frame(*parts))
    return reply(reader)


@contextmanager
def server(binary, mode, directory):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    args = [binary, f"127.0.0.1:{port}", "64"]
    if mode == "sync":
        args += [directory, "sync"]
    proc = subprocess.Popen(args, stdout=subprocess.DEVNULL)
    try:
        for _ in range(500):
            if proc.poll() is not None:
                raise RuntimeError(f"server exited with {proc.returncode}")
            try:
                with peer(port) as c:
                    if command(c, b"PING") == b"+PONG":
                        break
            except OSError:
                pass
            time.sleep(.02)
        else:
            raise TimeoutError("server startup")
        yield port, proc.pid
    finally:
        proc.kill()
        proc.wait()


def batch_worker(port, until, number):
    key = f"k{number}".encode()
    second = key + b"b"
    sequence = array("Q")
    with peer(port) as (sock, reader):
        while time.monotonic() < until:
            count = len(sequence)
            size = 524288 if count % 32 == 0 else 64
            value = (bytes([number, 0, 13, 10, 255, count % 256]) * (size // 6 + 1))[:size]
            sock.sendall(
                frame(b"SET", key, value, b"NX", b"PX", b"600000")
                + frame(b"SET", key, b"wrong", b"NX") + frame(b"GETDEL", key)
                + frame(b"MSET", key, b"first", second, value, key, b"last")
                + frame(b"MGET", key, second) + frame(b"DEL", second, key, second)
                + frame(b"INCR", b"counter")
            )
            expected = [b"+OK", b"$-1", value, b"+OK", [b"last", value], b":2"]
            assert [reply(reader) for _ in expected] == expected
            integer = reply(reader)
            assert integer.startswith(b":")
            sequence.append(int(integer[1:]))
    return sequence


def verify(port, count, workers):
    with peer(port) as c:
        keys = [f"k{t}{s}".encode() for t in range(workers) for s in ("", "b")]
        assert command(c, b"MGET", *keys) == [b"$-1"] * len(keys)
        assert command(c, b"GET", b"counter") == str(count).encode()


def memory(pid):
    lines = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    selected = ("Pss:", "Rss:", "Anonymous:")
    return {k.rstrip(":"): int(line.split()[1]) for line in lines for k in selected if line.startswith(k)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("mode", choices=("memory", "sync"))
    parser.add_argument("--seconds", type=int, default=900)
    args = parser.parse_args()
    binary = args.binary.resolve()
    workers, checkpoints = 8, 0
    samples = []
    with tempfile.TemporaryDirectory() as tmp:
        db = Path(tmp) / "db"
        with server(binary, args.mode, db) as (port, pid):
            start = time.monotonic()
            end = start + args.seconds
            with ThreadPoolExecutor(max_workers=workers) as pool:
                jobs = [pool.submit(batch_worker, port, end, i) for i in range(workers)]
                with peer(port) as c:
                    while time.monotonic() < end:
                        samples.append(dict(time_s=round(time.monotonic()-start, 2), **memory(pid)))
                        if args.mode == "sync":
                            assert command(c, b"NZSYNC") == b"+OK"
                            if len(samples) % 4 == 0:
                                assert command(c, b"NZCHECKPOINT") == b"+OK"
                                checkpoints += 1
                        time.sleep(min(2, max(0, end-time.monotonic())))
                sequences = [j.result() for j in jobs]
            total = sum(map(len, sequences))
            assert total > 0
            seen = bytearray(total + 1)
            for sequence in sequences:
                for n in sequence:
                    assert 1 <= n <= total and not seen[n]
                    seen[n] = 1
            verify(port, total, workers)
            end_memory = memory(pid)
            elapsed = time.monotonic() - start
        if args.mode == "sync":
            with server(binary, args.mode, db) as (port, _):
                verify(port, total, workers)
    print(json.dumps(dict(mode=args.mode, seconds=elapsed, commands=7*total, increments=total,
                          checkpoints=checkpoints, memory_samples_kib=samples, end_kib=end_memory,
                          recovered_after_sigkill=args.mode == "sync",
                          binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())))


if __name__ == "__main__":
    main()
